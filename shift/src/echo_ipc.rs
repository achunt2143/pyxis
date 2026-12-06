//! Shift registration and duplex IPC broker over the Echo bus.
//!
//! Connects to `echo-daemon` over Unix domain socket, registers
//! `org.pyxis.Shift`, handles incoming method calls concurrently via a
//! cancel-safe frame reader task, emits real lifecycle signals, and
//! reconnects automatically if the bus restarts.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use dashmap::DashMap;
use parking_lot::{Mutex as ParkingMutex, RwLock};
use serde_json::{json, Value};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, error, info, warn};

use pyxis_echo::{
    ArgumentDefinition, Message, MessageHeader, MessageType, MethodDefinition, ServiceInterface,
    SignalDefinition, UnixSocketTransport,
};

use crate::lifecycle::{LifecycleEvent, ProcessLifecycle};
use crate::process::{Process, ProcessInfo, ProcessState};
use crate::resources::{sample_system_resources, ResourceLimit, ResourceManager, ResourceUsage};
use crate::signals::SignalHandler;
#[cfg(test)]
use crate::systemd::MockUnitManager;
use crate::systemd::{sanitize_unit_component, SystemdUnitManager, TransientUnitSpec, UnitManager};
use crate::tree::{ProcessNode, ProcessTree};
use crate::ProcessLaunchConfig;

/// Resolve the Echo daemon Unix socket path.
///
/// Mirrors Evo's broker: `PYXIS_ECHO_SOCKET`, then `$XDG_RUNTIME_DIR/pyxis/echo.sock`,
/// then `$PYXIS_RUNTIME_DIR/pyxis/echo.sock` (the session user's runtime dir,
/// from `session.env`), then `/run/user/1000/pyxis/echo.sock` (the default
/// session user's), falling back to `/tmp/pyxis/echo.sock`.
pub fn resolve_echo_socket_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("PYXIS_ECHO_SOCKET") {
        if !explicit.trim().is_empty() {
            return PathBuf::from(explicit);
        }
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        let candidate = PathBuf::from(runtime_dir).join("pyxis").join("echo.sock");
        if candidate.exists() || candidate.parent().is_some_and(|p| p.exists()) {
            return candidate;
        }
    }
    if let Ok(runtime_dir) = std::env::var("PYXIS_RUNTIME_DIR") {
        let candidate = PathBuf::from(runtime_dir).join("pyxis").join("echo.sock");
        if candidate.exists() {
            return candidate;
        }
    }
    let session_sock = PathBuf::from("/run/user/1000/pyxis/echo.sock");
    if session_sock.exists() {
        return session_sock;
    }
    PathBuf::from("/tmp/pyxis/echo.sock")
}

/// Echo IPC service and shared state for Shift process management.
#[derive(Clone)]
pub struct ShiftEchoService {
    service_name: String,
    outbound_tx: Arc<RwLock<Option<mpsc::UnboundedSender<Message>>>>,
    connected: Arc<AtomicBool>,
    pub(crate) processes: Arc<DashMap<u32, Arc<Process>>>,
    pub(crate) launch_configs: Arc<DashMap<u32, ProcessLaunchConfig>>,
    pub(crate) process_tree: Arc<RwLock<ProcessTree>>,
    pub(crate) resource_manager: Arc<ResourceManager>,
    pub(crate) signal_handler: Arc<SignalHandler>,
    pub(crate) lifecycle: Arc<ProcessLifecycle>,
    pub(crate) unit_manager: Arc<dyn UnitManager>,
    next_pid: Arc<ParkingMutex<u32>>,
    unit_seq: Arc<ParkingMutex<u64>>,
}

impl ShiftEchoService {
    /// Create a new Shift service backed by the real systemd unit manager
    /// (or `MockUnitManager` under `#[cfg(test)]`).
    pub fn new() -> Result<Self> {
        #[cfg(test)]
        let unit_manager: Arc<dyn UnitManager> = Arc::new(MockUnitManager::new());
        #[cfg(not(test))]
        let unit_manager: Arc<dyn UnitManager> = Arc::new(SystemdUnitManager);
        #[cfg(test)]
        let _ = std::marker::PhantomData::<SystemdUnitManager>;

        Self::with_unit_manager(unit_manager)
    }

    /// Create a Shift service with an explicit [`UnitManager`] backend.
    pub fn with_unit_manager(unit_manager: Arc<dyn UnitManager>) -> Result<Self> {
        let processes = Arc::new(DashMap::new());
        let process_tree = Arc::new(RwLock::new(ProcessTree::new()));
        let resource_manager = Arc::new(ResourceManager::new()?);
        let signal_handler = Arc::new(SignalHandler::new()?);
        let lifecycle = Arc::new(ProcessLifecycle::new());
        let next_pid = Arc::new(ParkingMutex::new(1000));
        Self::with_state(
            processes,
            process_tree,
            resource_manager,
            signal_handler,
            lifecycle,
            unit_manager,
            next_pid,
        )
    }

    /// Create a Shift Echo service sharing pre-built state with [`crate::Shift`].
    pub fn with_state(
        processes: Arc<DashMap<u32, Arc<Process>>>,
        process_tree: Arc<RwLock<ProcessTree>>,
        resource_manager: Arc<ResourceManager>,
        signal_handler: Arc<SignalHandler>,
        lifecycle: Arc<ProcessLifecycle>,
        unit_manager: Arc<dyn UnitManager>,
        next_pid: Arc<ParkingMutex<u32>>,
    ) -> Result<Self> {
        debug!("Initializing Shift Echo service");
        let service = ShiftEchoService {
            service_name: "org.pyxis.Shift".to_string(),
            outbound_tx: Arc::new(RwLock::new(None)),
            connected: Arc::new(AtomicBool::new(false)),
            processes,
            launch_configs: Arc::new(DashMap::new()),
            process_tree,
            resource_manager,
            signal_handler,
            lifecycle,
            unit_manager,
            next_pid,
            unit_seq: Arc::new(ParkingMutex::new(1)),
        };
        info!("Shift service created: {}", service.service_name);
        Ok(service)
    }

    fn allocate_bookkeeping_id(&self) -> u32 {
        let mut next = self.next_pid.lock();
        let pid = *next;
        *next += 1;
        if *next > 65_535 {
            *next = 1000;
        }
        pid
    }

    fn allocate_unit_name(&self, app_id: &str, pid: u32) -> String {
        let mut seq = self.unit_seq.lock();
        let n = *seq;
        *seq += 1;
        format!("pyxis-proc-{}-{}-{}.service", sanitize_unit_component(app_id), pid, n)
    }

    /// Build the Echo `ServiceInterface` descriptor for `org.pyxis.Shift`.
    pub fn service_interface(&self) -> ServiceInterface {
        let methods = vec![
            MethodDefinition {
                name: "LaunchProcess".to_string(),
                input_args: vec![
                    ArgumentDefinition { name: "app_id".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "executable".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "args".to_string(), arg_type: "v".to_string() },
                    ArgumentDefinition { name: "env".to_string(), arg_type: "v".to_string() },
                ],
                output_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
            },
            MethodDefinition {
                name: "SpawnProcess".to_string(),
                input_args: vec![
                    ArgumentDefinition { name: "app_id".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "executable".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "args".to_string(), arg_type: "v".to_string() },
                    ArgumentDefinition { name: "env".to_string(), arg_type: "v".to_string() },
                ],
                output_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
            },
            MethodDefinition {
                name: "TerminateProcess".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "exit_code".to_string(), arg_type: "i".to_string() }],
            },
            MethodDefinition {
                name: "KillProcess".to_string(),
                input_args: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "signal".to_string(), arg_type: "i".to_string() },
                ],
                output_args: vec![],
            },
            MethodDefinition {
                name: "RestartProcess".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
            },
            MethodDefinition {
                name: "SuspendProcess".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![],
            },
            MethodDefinition {
                name: "ResumeProcess".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![],
            },
            MethodDefinition {
                name: "GetProcess".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "process_info".to_string(), arg_type: "v".to_string() }],
            },
            MethodDefinition {
                name: "ListProcesses".to_string(),
                input_args: vec![],
                output_args: vec![ArgumentDefinition { name: "processes".to_string(), arg_type: "v".to_string() }],
            },
            MethodDefinition {
                name: "GetProcessTree".to_string(),
                input_args: vec![ArgumentDefinition { name: "parent_pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "tree".to_string(), arg_type: "v".to_string() }],
            },
            MethodDefinition {
                name: "GetResourceUsage".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "usage".to_string(), arg_type: "v".to_string() }],
            },
            MethodDefinition {
                name: "GetProcessResources".to_string(),
                input_args: vec![ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() }],
                output_args: vec![ArgumentDefinition { name: "usage".to_string(), arg_type: "v".to_string() }],
            },
            MethodDefinition {
                name: "SetResourceLimits".to_string(),
                input_args: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "limits".to_string(), arg_type: "v".to_string() },
                ],
                output_args: vec![],
            },
            MethodDefinition {
                name: "GetSystemResources".to_string(),
                input_args: vec![],
                output_args: vec![ArgumentDefinition { name: "system".to_string(), arg_type: "v".to_string() }],
            },
        ];

        let signals = vec![
            SignalDefinition {
                name: "ProcessCreated".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "app_id".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "timestamp".to_string(), arg_type: "s".to_string() },
                ],
            },
            SignalDefinition {
                name: "ProcessTerminated".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "exit_code".to_string(), arg_type: "i".to_string() },
                    ArgumentDefinition { name: "timestamp".to_string(), arg_type: "s".to_string() },
                ],
            },
            SignalDefinition {
                name: "ProcessSuspended".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "timestamp".to_string(), arg_type: "s".to_string() },
                ],
            },
            SignalDefinition {
                name: "ProcessResumed".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "timestamp".to_string(), arg_type: "s".to_string() },
                ],
            },
            SignalDefinition {
                name: "ProcessFailed".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "error".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "timestamp".to_string(), arg_type: "s".to_string() },
                ],
            },
            SignalDefinition {
                name: "ResourceLimitExceeded".to_string(),
                arguments: vec![
                    ArgumentDefinition { name: "pid".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "resource".to_string(), arg_type: "s".to_string() },
                    ArgumentDefinition { name: "limit".to_string(), arg_type: "u".to_string() },
                    ArgumentDefinition { name: "current".to_string(), arg_type: "u".to_string() },
                ],
            },
        ];

        ServiceInterface {
            name: self.service_name.clone(),
            methods,
            signals,
            properties: vec![],
        }
    }

    /// Spawn the persistent duplex Echo broker loop, returning a handle and
    /// waiting briefly for the first registration attempt to settle.
    pub async fn start_broker(&self) -> Result<tokio::task::JoinHandle<()>> {
        self.start_broker_on(resolve_echo_socket_path()).await
    }

    /// Spawn the duplex Echo broker loop against an explicit socket path.
    pub async fn start_broker_on(&self, socket_path: PathBuf) -> Result<tokio::task::JoinHandle<()>> {
        let (first_tx, first_rx) = oneshot::channel();
        let service = self.clone();

        let handle = tokio::spawn(async move {
            service.broker_loop(socket_path, Some(first_tx)).await;
        });

        match tokio::time::timeout(std::time::Duration::from_secs(5), first_rx).await {
            Ok(Ok(Ok(()))) => Ok(handle),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) | Err(_) => Err(anyhow!("Timed out waiting for initial Echo registration")),
        }
    }

    /// Legacy compatibility wrapper: starts the broker loop if not already connected.
    pub async fn register(&mut self) -> Result<()> {
        let _handle = self.start_broker().await?;
        Ok(())
    }

    async fn broker_loop(
        self,
        socket_path: PathBuf,
        mut first_result: Option<oneshot::Sender<Result<()>>>,
    ) {
        loop {
            match UnixStream::connect(&socket_path).await {
                Ok(stream) => {
                    info!("Shift connected to Echo bus at {:?}", socket_path);
                    let (mut read_half, mut write_half) = stream.into_split();

                    let handshake = Message {
                        header: MessageHeader {
                            message_id: uuid::Uuid::new_v4().to_string(),
                            message_type: MessageType::Handshake,
                            sender: None,
                            destination: "org.pyxis.Echo".to_string(),
                            interface: "Bus".to_string(),
                            method: "Handshake".to_string(),
                            signature: String::new(),
                            reply_to: None,
                            timestamp: chrono::Utc::now().timestamp_millis() as u64,
                        },
                        body: json!({ "client": "pyxis-shift", "version": "0.1.0" }),
                    };
                    if let Err(e) = send_msg(&mut write_half, &handshake).await {
                        error!("Shift handshake send failed: {e}");
                        if let Some(tx) = first_result.take() {
                            let _ = tx.send(Err(anyhow!("handshake send failed: {e}")));
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        continue;
                    }
                    if let Err(e) = recv_msg(&mut read_half).await {
                        error!("Shift handshake ack failed: {e}");
                        if let Some(tx) = first_result.take() {
                            let _ = tx.send(Err(anyhow!("handshake ack failed: {e}")));
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        continue;
                    }

                    let reg = Message::method_call(
                        "org.pyxis.Echo",
                        "Bus",
                        "RegisterService",
                        json!({
                            "name": self.service_name,
                            "interface": self.service_interface(),
                        }),
                    );
                    let reg_msg = match reg {
                        Ok(m) => m,
                        Err(e) => {
                            if let Some(tx) = first_result.take() {
                                let _ = tx.send(Err(e));
                            }
                            return;
                        }
                    };
                    let reg_id = reg_msg.header.message_id.clone();
                    if let Err(e) = send_msg(&mut write_half, &reg_msg).await {
                        error!("Shift RegisterService send failed: {e}");
                        if let Some(tx) = first_result.take() {
                            let _ = tx.send(Err(anyhow!("RegisterService failed: {e}")));
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        continue;
                    }

                    // Cancel-safe frame reader task so select! never drops half a frame.
                    let (frames_tx, mut frames_rx) = mpsc::channel::<Result<Message>>(64);
                    let reader = tokio::spawn(async move {
                        loop {
                            let res = recv_msg(&mut read_half).await;
                            let failed = res.is_err();
                            if frames_tx.send(res).await.is_err() || failed {
                                break;
                            }
                        }
                    });
                    struct AbortOnDrop(tokio::task::JoinHandle<()>);
                    impl Drop for AbortOnDrop {
                        fn drop(&mut self) {
                            self.0.abort();
                        }
                    }
                    let _reader = AbortOnDrop(reader);

                    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
                    *self.outbound_tx.write() = Some(out_tx);
                    self.connected.store(true, Ordering::Release);

                    loop {
                        tokio::select! {
                            incoming = frames_rx.recv() => {
                                let msg = match incoming {
                                    Some(Ok(m)) => m,
                                    Some(Err(e)) => {
                                        warn!("Shift Echo stream error: {e}");
                                        break;
                                    }
                                    None => {
                                        warn!("Shift Echo reader closed");
                                        break;
                                    }
                                };
                                match msg.header.message_type {
                                    MessageType::MethodReturn | MessageType::Error => {
                                        if msg.header.reply_to.as_deref() == Some(reg_id.as_str()) {
                                            if msg.header.message_type == MessageType::MethodReturn {
                                                info!("Shift registered '{}' with Echo daemon", self.service_name);
                                                if let Some(tx) = first_result.take() {
                                                    let _ = tx.send(Ok(()));
                                                }
                                            } else {
                                                let err = anyhow!("Shift registration refused: {}", msg.body);
                                                error!("{err}");
                                                if let Some(tx) = first_result.take() {
                                                    let _ = tx.send(Err(err));
                                                }
                                            }
                                        }
                                    }
                                    MessageType::Signal => {}
                                    MessageType::MethodCall | MessageType::EchoServiceCall => {
                                        let reply = self.dispatch_incoming(msg).await;
                                        if let Err(e) = send_msg(&mut write_half, &reply).await {
                                            warn!("Shift failed writing reply: {e}");
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            outbound = out_rx.recv() => {
                                match outbound {
                                    Some(msg) => {
                                        if let Err(e) = send_msg(&mut write_half, &msg).await {
                                            warn!("Shift failed sending outbound signal: {e}");
                                            break;
                                        }
                                    }
                                    None => break,
                                }
                            }
                        }
                    }

                    self.connected.store(false, Ordering::Release);
                    *self.outbound_tx.write() = None;
                }
                Err(e) => {
                    debug!("Shift waiting for Echo socket {:?}: {}", socket_path, e);
                    if let Some(tx) = first_result.take() {
                        let _ = tx.send(Err(anyhow!("Echo connect failed: {e}")));
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    }

    async fn dispatch_incoming(&self, msg: Message) -> Message {
        let msg_id = msg.header.message_id.clone();
        let method = msg.header.method.as_str();
        let body = &msg.body;

        let result: Result<Value> = match method {
            "LaunchProcess" | "SpawnProcess" => {
                let app_id = body["app_id"].as_str().unwrap_or("");
                let executable = body["executable"].as_str().unwrap_or("");
                let args = body.get("args").cloned().unwrap_or(Value::Null);
                let working_dir = body["working_dir"].as_str().unwrap_or("/").to_string();
                let memory_limit_mb = body["memory_limit_mb"].as_u64().map(|m| m as u32).unwrap_or(256);
                let parsed_args: Vec<String> = match args {
                    Value::Array(arr) => arr.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                    Value::String(s) => s.split_whitespace().map(str::to_string).collect(),
                    _ => Vec::new(),
                };
                let mut env_map = HashMap::new();
                if let Some(obj) = body.get("env").and_then(|v| v.as_object()) {
                    for (k, v) in obj {
                        env_map.insert(k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
                    }
                }
                let parent_pid = body.get("parent_pid")
                    .or_else(|| body.get("env").and_then(|e| e.get("parent_pid")))
                    .and_then(|v| v.as_u64())
                    .map(|p| p as u32);
                let config = ProcessLaunchConfig {
                    app_id: app_id.to_string(),
                    executable: if executable.is_empty() { app_id.to_string() } else { executable.to_string() },
                    args: parsed_args,
                    env: env_map,
                    working_dir,
                    parent_pid,
                    memory_limit_mb,
                    ..Default::default()
                };
                self.launch_with_config(config)
                    .await
                    .map(|info| json!({
                        "pid": info.pid,
                        "os_pid": info.os_pid,
                        "unit_name": info.unit_name,
                    }))
            }
            "TerminateProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.handle_terminate_process(pid)
                    .await
                    .map(|exit_code| json!({ "exit_code": exit_code }))
            }
            "KillProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                let sig = body["signal"].as_i64().unwrap_or(libc::SIGKILL as i64) as i32;
                self.handle_kill_process(pid, sig)
                    .await
                    .map(|()| json!({ "success": true }))
            }
            "RestartProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.restart_process(pid)
                    .await
                    .map(|info| json!({ "pid": info.pid, "os_pid": info.os_pid, "unit_name": info.unit_name }))
            }
            "SuspendProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.handle_suspend_process(pid)
                    .await
                    .map(|()| json!({ "success": true }))
            }
            "ResumeProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.handle_resume_process(pid)
                    .await
                    .map(|()| json!({ "success": true }))
            }
            "GetProcess" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.handle_get_process(pid).await
            }
            "ListProcesses" => self.handle_list_processes().await,
            "GetProcessTree" => {
                let ppid = body["parent_pid"].as_u64().unwrap_or(0) as u32;
                self.handle_get_process_tree(ppid).await
            }
            "GetResourceUsage" | "GetProcessResources" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                self.handle_get_resource_usage(pid).await
            }
            "SetResourceLimits" => {
                let pid = body["pid"].as_u64().unwrap_or(0) as u32;
                let limits = body.get("limits").cloned().unwrap_or_else(|| body.clone());
                self.handle_set_resource_limits(pid, limits)
                    .await
                    .map(|()| json!({ "success": true }))
            }
            "GetSystemResources" => sample_system_resources(),
            other => Err(anyhow!("Unknown org.pyxis.Shift method: {other}")),
        };

        match result {
            Ok(val) => Message::method_return(msg_id, val),
            Err(e) => Message::error(msg_id, &e.to_string()),
        }
    }

    // ========================================================================
    // SIGNAL EMISSION
    // ========================================================================

    async fn emit_signal(&self, signal_name: &str, data: Value) -> Result<()> {
        let tx_opt = self.outbound_tx.read().clone();
        if let Some(tx) = tx_opt {
            let msg = Message::signal(&self.service_name, signal_name, data)?;
            let _ = tx.send(msg);
        } else {
            debug!("Shift not connected to Echo bus; skipping {} signal", signal_name);
        }
        Ok(())
    }

    pub async fn emit_process_created(&self, pid: u32, app_id: &str) -> Result<()> {
        self.emit_signal(
            "ProcessCreated",
            json!({
                "pid": pid,
                "app_id": app_id,
                "timestamp": chrono::Utc::now().to_rfc3339(),
            }),
        )
        .await
    }

    pub async fn emit_process_terminated(&self, pid: u32, exit_code: i32) -> Result<()> {
        self.emit_signal(
            "ProcessTerminated",
            json!({
                "pid": pid,
                "exit_code": exit_code,
                "timestamp": chrono::Utc::now().to_rfc3339(),
            }),
        )
        .await
    }

    pub async fn emit_process_suspended(&self, pid: u32) -> Result<()> {
        self.emit_signal(
            "ProcessSuspended",
            json!({
                "pid": pid,
                "timestamp": chrono::Utc::now().to_rfc3339(),
            }),
        )
        .await
    }

    pub async fn emit_process_resumed(&self, pid: u32) -> Result<()> {
        self.emit_signal(
            "ProcessResumed",
            json!({
                "pid": pid,
                "timestamp": chrono::Utc::now().to_rfc3339(),
            }),
        )
        .await
    }

    pub async fn emit_process_failed(&self, pid: u32, error: &str) -> Result<()> {
        self.emit_signal(
            "ProcessFailed",
            json!({
                "pid": pid,
                "error": error,
                "timestamp": chrono::Utc::now().to_rfc3339(),
            }),
        )
        .await
    }

    pub async fn emit_resource_limit_exceeded(
        &self,
        pid: u32,
        resource: &str,
        limit: u32,
        current: u32,
    ) -> Result<()> {
        self.emit_signal(
            "ResourceLimitExceeded",
            json!({
                "pid": pid,
                "resource": resource,
                "limit": limit,
                "current": current,
            }),
        )
        .await
    }

    // ========================================================================
    // SHARED SUPERVISION CORE
    // ========================================================================

    pub async fn launch_with_config(&self, config: ProcessLaunchConfig) -> Result<ProcessInfo> {
        let app_id = config.app_id.trim();
        if app_id.is_empty() {
            return Err(anyhow!("LaunchProcess requires non-empty app_id"));
        }
        if config.executable.trim().is_empty() {
            return Err(anyhow!("LaunchProcess requires non-empty executable"));
        }

        let pid = self.allocate_bookkeeping_id();
        let unit_name = self.allocate_unit_name(app_id, pid);

        let spec = TransientUnitSpec {
            unit_name: unit_name.clone(),
            slice: "pyxis.slice".to_string(),
            executable: config.executable.clone(),
            args: config.args.clone(),
            working_dir: (!config.working_dir.is_empty()).then(|| config.working_dir.clone()),
            env: config.env.clone(),
            memory_limit_mb: Some(config.memory_limit_mb),
            cpu_shares: Some(config.cpu_shares),
            max_threads: None,
            nice: Some(config.nice),
        };
        let status = self.unit_manager.start_transient(spec).await?;

        let process = Process::new(pid, status.main_pid, Some(unit_name.clone()), config.clone())?;
        process.update_state(ProcessState::Running);
        let info = process.get_info();

        self.processes.insert(pid, Arc::new(process));
        self.launch_configs.insert(pid, config.clone());
        {
            let mut tree = self.process_tree.write();
            tree.add_process(pid, config.parent_pid, app_id)?;
        }
        self.resource_manager.account_process(pid)?;
        self.resource_manager.set_limits(
            pid,
            ResourceLimit {
                memory_limit_mb: config.memory_limit_mb,
                cpu_shares: config.cpu_shares,
                io_priority: config.io_priority,
                ..Default::default()
            },
        )?;
        self.signal_handler.register_handler(pid)?;
        self.lifecycle.record_event(pid, LifecycleEvent::Started)?;
        self.emit_process_created(pid, app_id).await?;

        info!(
            "Process launched via systemd unit {}: app_id={}, pid={}, os_pid={:?}",
            unit_name, app_id, pid, status.main_pid
        );
        Ok(info)
    }

    pub async fn handle_launch_process(
        &self,
        app_id: &str,
        args: &str,
        env: Value,
    ) -> Result<u32> {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return Err(anyhow!("LaunchProcess requires non-empty app_id"));
        }
        let parsed_args: Vec<String> = if args.trim().is_empty() {
            Vec::new()
        } else {
            args.split_whitespace().map(str::to_string).collect()
        };
        let mut env_map = HashMap::new();
        if let Some(obj) = env.as_object() {
            for (k, v) in obj {
                env_map.insert(k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
            }
        }
        let parent_pid = env.get("parent_pid").and_then(|v| v.as_u64()).map(|p| p as u32);
        let info = self
            .launch_with_config(ProcessLaunchConfig {
                app_id: app_id.to_string(),
                executable: app_id.to_string(),
                args: parsed_args,
                env: env_map,
                parent_pid,
                ..Default::default()
            })
            .await?;
        Ok(info.pid)
    }

    fn cleanup_tracked(&self, pid: u32, event: LifecycleEvent) -> Result<()> {
        self.launch_configs.remove(&pid);
        self.lifecycle.record_event(pid, event)?;
        self.resource_manager.cleanup_process(pid)?;
        self.signal_handler.unregister_handler(pid)?;
        let mut tree = self.process_tree.write();
        let _ = tree.remove_process(pid);
        Ok(())
    }

    pub async fn terminate_with_signal(&self, pid: u32, signal: i32) -> Result<i32> {
        let (_k, process) = self
            .processes
            .remove(&pid)
            .ok_or_else(|| anyhow!("Process {} not found", pid))?;

        if let Some(unit) = process.unit_name.as_deref() {
            if signal == libc::SIGTERM {
                self.unit_manager.stop_unit(unit).await?;
            } else {
                self.unit_manager.kill_unit(unit, signal).await?;
            }
        } else {
            process.send_signal(signal)?;
        }

        self.cleanup_tracked(pid, LifecycleEvent::Terminated)?;
        let exit_code = if signal == libc::SIGTERM { 0 } else { 128 + signal };
        self.emit_process_terminated(pid, exit_code).await?;
        Ok(exit_code)
    }

    pub async fn handle_terminate_process(&self, pid: u32) -> Result<i32> {
        self.terminate_with_signal(pid, libc::SIGTERM).await
    }

    pub async fn handle_kill_process(&self, pid: u32, signal: i32) -> Result<()> {
        if signal == libc::SIGKILL || signal == libc::SIGTERM {
            let _ = self.terminate_with_signal(pid, signal).await?;
        } else {
            let process = self
                .processes
                .get(&pid)
                .ok_or_else(|| anyhow!("Process {} not found", pid))?;
            if let Some(unit) = process.unit_name.as_deref() {
                self.unit_manager.kill_unit(unit, signal).await?;
            } else {
                process.send_signal(signal)?;
            }
        }
        Ok(())
    }

    pub async fn restart_process(&self, pid: u32) -> Result<ProcessInfo> {
        let config = self
            .launch_configs
            .get(&pid)
            .map(|c| c.clone())
            .ok_or_else(|| anyhow!("Process {} has no launch configuration", pid))?;
        let _ = self.terminate_with_signal(pid, libc::SIGTERM).await?;
        self.launch_with_config(config).await
    }

    pub async fn handle_suspend_process(&self, pid: u32) -> Result<()> {
        let process = self
            .processes
            .get(&pid)
            .ok_or_else(|| anyhow!("Process {} not found", pid))?;
        if let Some(unit) = process.unit_name.as_deref() {
            self.unit_manager.kill_unit(unit, libc::SIGSTOP).await?;
        } else {
            process.send_signal(libc::SIGSTOP)?;
        }
        process.update_state(ProcessState::Suspended);
        self.lifecycle.record_event(pid, LifecycleEvent::Suspended)?;
        self.emit_process_suspended(pid).await?;
        Ok(())
    }

    pub async fn handle_resume_process(&self, pid: u32) -> Result<()> {
        let process = self
            .processes
            .get(&pid)
            .ok_or_else(|| anyhow!("Process {} not found", pid))?;
        if let Some(unit) = process.unit_name.as_deref() {
            self.unit_manager.kill_unit(unit, libc::SIGCONT).await?;
        } else {
            process.send_signal(libc::SIGCONT)?;
        }
        process.update_state(ProcessState::Running);
        self.lifecycle.record_event(pid, LifecycleEvent::Resumed)?;
        self.emit_process_resumed(pid).await?;
        Ok(())
    }

    /// Query systemd units for every tracked process, updating `os_pid` and
    /// removing units that have exited or failed.
    pub async fn reconcile_units(&self) -> Result<()> {
        let snapshot: Vec<(u32, String)> = self
            .processes
            .iter()
            .filter_map(|e| e.value().unit_name.clone().map(|u| (*e.key(), u)))
            .collect();

        for (pid, unit_name) in snapshot {
            let status = match self.unit_manager.query_unit(&unit_name).await {
                Ok(s) => s,
                Err(e) => {
                    debug!("query_unit({}) failed: {}", unit_name, e);
                    continue;
                }
            };
            match status {
                Some(st) if st.is_live() => {
                    if let Some(proc_ref) = self.processes.get(&pid) {
                        if let Some(main_pid) = st.main_pid {
                            proc_ref.set_kernel_pid(Some(main_pid));
                        }
                    }
                }
                Some(st) => {
                    self.processes.remove(&pid);
                    let exit_code = st.exec_main_status.unwrap_or(0);
                    if st.has_failed() {
                        self.cleanup_tracked(pid, LifecycleEvent::Failed)?;
                        self.emit_process_failed(
                            pid,
                            &format!("unit {} failed (status {})", unit_name, exit_code),
                        )
                        .await?;
                    } else {
                        self.cleanup_tracked(pid, LifecycleEvent::Exited)?;
                        self.emit_process_terminated(pid, exit_code).await?;
                    }
                }
                None => {
                    self.processes.remove(&pid);
                    self.cleanup_tracked(pid, LifecycleEvent::Exited)?;
                    self.emit_process_terminated(pid, 0).await?;
                }
            }
        }
        Ok(())
    }

    /// Sample real `/proc/<os_pid>` metrics (and systemd cgroup stats when available).
    pub async fn sample_all_resources(&self) -> Result<()> {
        let entries: Vec<(u32, Option<u32>, Option<String>)> = self
            .processes
            .iter()
            .map(|e| (*e.key(), e.value().kernel_pid(), e.value().unit_name.clone()))
            .collect();

        for (pid, os_pid, unit_name) in entries {
            if let Some(real_pid) = os_pid {
                if let Ok(usage) = self.resource_manager.sample_os_process(pid, real_pid) {
                    if let Ok(status) = self.resource_manager.check_limits(pid) {
                        if !status.memory_ok {
                            if let Some(lim) = self.resource_manager.get_limits(pid) {
                                let _ = self
                                    .emit_resource_limit_exceeded(
                                        pid,
                                        "memory",
                                        lim.memory_limit_mb,
                                        usage.memory_mb,
                                    )
                                    .await;
                            }
                        }
                    }
                    continue;
                }
            }
            if let Some(unit) = unit_name {
                if let Ok(Some(st)) = self.unit_manager.query_unit(&unit).await {
                    let existing = self.resource_manager.get_usage(pid).ok();
                    let mem_mb = st
                        .memory_current_bytes
                        .map(|b| (b / (1024 * 1024)) as u32)
                        .unwrap_or_else(|| existing.as_ref().map(|u| u.memory_mb).unwrap_or(0));
                    let cpu_ms = st
                        .cpu_usage_nsec
                        .map(|n| n / 1_000_000)
                        .unwrap_or_else(|| existing.as_ref().map(|u| u.cpu_time_ms).unwrap_or(0));
                    let _ = self.resource_manager.update_usage(
                        pid,
                        ResourceUsage {
                            pid,
                            memory_mb: mem_mb,
                            cpu_percent: existing.as_ref().map(|u| u.cpu_percent).unwrap_or(0.0),
                            cpu_time_ms: cpu_ms,
                            io_read_bytes: existing.as_ref().map(|u| u.io_read_bytes).unwrap_or(0),
                            io_write_bytes: existing.as_ref().map(|u| u.io_write_bytes).unwrap_or(0),
                            num_threads: existing.as_ref().map(|u| u.num_threads).unwrap_or(1),
                            num_fds: existing.as_ref().map(|u| u.num_fds).unwrap_or(3),
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub async fn handle_get_process(&self, pid: u32) -> Result<Value> {
        let process = self
            .processes
            .get(&pid)
            .ok_or_else(|| anyhow!("Process {} not found", pid))?;
        let info = process.get_info();
        let usage = self.resource_manager.get_usage(pid).ok();
        let limits = self.resource_manager.get_limits(pid);

        Ok(json!({
            "pid": info.pid,
            "os_pid": info.os_pid,
            "unit_name": info.unit_name,
            "app_id": info.app_id,
            "executable": info.executable,
            "state": info.state_string().to_lowercase(),
            "created_at": info.created_at,
            "uptime_seconds": info.uptime_seconds,
            "memory_mb": usage.as_ref().map(|u| u.memory_mb).unwrap_or(0),
            "cpu_percent": usage.as_ref().map(|u| u.cpu_percent).unwrap_or(0.0),
            "limits": limits,
        }))
    }

    pub async fn handle_list_processes(&self) -> Result<Value> {
        let mut list: Vec<Value> = self
            .processes
            .iter()
            .map(|entry| {
                let info = entry.value().get_info();
                json!({
                    "pid": info.pid,
                    "os_pid": info.os_pid,
                    "unit_name": info.unit_name,
                    "app_id": info.app_id,
                    "executable": info.executable,
                    "state": info.state_string().to_lowercase(),
                    "created_at": info.created_at,
                    "uptime_seconds": info.uptime_seconds,
                })
            })
            .collect();
        list.sort_by_key(|v| v["pid"].as_u64().unwrap_or(0));
        Ok(Value::Array(list))
    }

    pub async fn handle_get_process_tree(&self, parent_pid: u32) -> Result<Value> {
        let tree = self.process_tree.read();
        if parent_pid == 0 {
            let nodes: Vec<ProcessNode> = tree.get_tree_structure();
            return Ok(json!({ "nodes": nodes }));
        }
        let node = tree.get_process_node(parent_pid);
        let children = tree.get_children(parent_pid);
        let descendants = tree.get_descendants(parent_pid);
        Ok(json!({
            "pid": parent_pid,
            "node": node,
            "children": children,
            "descendants": descendants,
        }))
    }

    pub async fn handle_get_resource_usage(&self, pid: u32) -> Result<Value> {
        let usage = self.resource_manager.get_usage(pid)?;
        Ok(json!({
            "pid": usage.pid,
            "memory_mb": usage.memory_mb,
            "cpu_percent": usage.cpu_percent,
            "cpu_time_ms": usage.cpu_time_ms,
            "io_read_bytes": usage.io_read_bytes,
            "io_write_bytes": usage.io_write_bytes,
            "fds": usage.num_fds,
            "threads": usage.num_threads,
        }))
    }

    pub async fn handle_set_resource_limits(&self, pid: u32, limits: Value) -> Result<()> {
        let unit_name = {
            let proc_ref = self
                .processes
                .get(&pid)
                .ok_or_else(|| anyhow!("Process {} not found", pid))?;
            proc_ref.unit_name.clone()
        };

        let current = self.resource_manager.get_limits(pid).unwrap_or_default();
        let updated = ResourceLimit {
            memory_limit_mb: limits
                .get("memory_limit_mb")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(current.memory_limit_mb),
            cpu_shares: limits
                .get("cpu_shares")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(current.cpu_shares),
            io_priority: limits
                .get("io_priority")
                .and_then(|v| v.as_u64())
                .map(|v| v as u8)
                .unwrap_or(current.io_priority),
            max_fds: limits
                .get("max_fds")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(current.max_fds),
            max_threads: limits
                .get("max_threads")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(current.max_threads),
        };
        if let Some(unit) = unit_name.as_deref() {
            self.unit_manager.set_properties(unit, &updated).await?;
        }
        self.resource_manager.set_limits(pid, updated)?;
        Ok(())
    }

    pub fn service_name(&self) -> &str {
        &self.service_name
    }

    pub fn is_registered(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
}

async fn send_msg<W: tokio::io::AsyncWrite + Unpin>(stream: &mut W, msg: &Message) -> Result<()> {
    let data = serde_json::to_vec(msg)?;
    UnixSocketTransport::send_message(stream, &data).await
}

async fn recv_msg<R: tokio::io::AsyncRead + Unpin>(stream: &mut R) -> Result<Message> {
    let data = UnixSocketTransport::recv_message(stream).await?;
    Ok(serde_json::from_slice(&data)?)
}

impl Default for ShiftEchoService {
    fn default() -> Self {
        Self::new().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_service_creation() {
        let service = ShiftEchoService::new();
        assert!(service.is_ok());
    }

    #[test]
    fn test_service_name() {
        let service = ShiftEchoService::new().unwrap();
        assert_eq!(service.service_name(), "org.pyxis.Shift");
    }

    #[test]
    fn test_not_registered_initially() {
        let service = ShiftEchoService::new().unwrap();
        assert!(!service.is_registered());
    }

    #[tokio::test]
    async fn test_signal_emission() {
        let service = ShiftEchoService::new().unwrap();
        assert!(service.emit_process_created(1234, "test.app").await.is_ok());
        assert!(service.emit_process_terminated(1234, 0).await.is_ok());
        assert!(service.emit_process_suspended(1234).await.is_ok());
        assert!(service.emit_process_resumed(1234).await.is_ok());
        assert!(service.emit_process_failed(1234, "Out of memory").await.is_ok());
    }

    #[tokio::test]
    async fn test_method_handlers() {
        let service = ShiftEchoService::new().unwrap();

        let initial = service.handle_list_processes().await.unwrap();
        assert_eq!(initial.as_array().unwrap().len(), 0);
        assert!(service.handle_get_process(1000).await.is_err());

        let pid = service
            .handle_launch_process("org.pyxis.files", "--open /etc", json!({}))
            .await
            .unwrap();
        assert_eq!(pid, 1000);

        let child_pid = service
            .handle_launch_process("org.pyxis.notes", "", json!({ "parent_pid": pid }))
            .await
            .unwrap();
        assert_eq!(child_pid, 1001);

        let listed = service.handle_list_processes().await.unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 2);

        let info = service.handle_get_process(pid).await.unwrap();
        assert_eq!(info["app_id"], "org.pyxis.files");
        assert_eq!(info["state"], "running");
        assert!(info["unit_name"].as_str().unwrap().starts_with("pyxis-proc-org.pyxis.files-"));

        let tree = service.handle_get_process_tree(pid).await.unwrap();
        assert_eq!(tree["children"], json!([child_pid]));

        service
            .handle_set_resource_limits(pid, json!({ "memory_limit_mb": 512 }))
            .await
            .unwrap();
        let info_after_limits = service.handle_get_process(pid).await.unwrap();
        assert_eq!(info_after_limits["limits"]["memory_limit_mb"], 512);

        service.sample_all_resources().await.unwrap();
        let usage = service.handle_get_resource_usage(pid).await.unwrap();
        assert_eq!(usage["pid"], pid);

        service.handle_suspend_process(pid).await.unwrap();
        assert_eq!(service.handle_get_process(pid).await.unwrap()["state"], "suspended");

        service.handle_resume_process(pid).await.unwrap();
        assert_eq!(service.handle_get_process(pid).await.unwrap()["state"], "running");

        service.handle_terminate_process(child_pid).await.unwrap();
        service.handle_terminate_process(pid).await.unwrap();
        assert!(service.handle_get_process(pid).await.is_err());
        assert_eq!(
            service.handle_list_processes().await.unwrap().as_array().unwrap().len(),
            0
        );
    }

    #[tokio::test]
    async fn reconcile_prunes_failed_and_exited_units() {
        let mock = Arc::new(MockUnitManager::new());
        let service = ShiftEchoService::with_unit_manager(mock.clone()).unwrap();
        let info = service
            .launch_with_config(ProcessLaunchConfig {
                app_id: "org.pyxis.notes".into(),
                executable: "/bin/true".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let unit = info.unit_name.unwrap();
        mock.simulate_exit(&unit, 1);

        service.reconcile_units().await.unwrap();
        assert!(service.handle_get_process(info.pid).await.is_err());
    }

    #[tokio::test]
    async fn duplex_echo_broker_serves_real_client_calls() {
        let sock_dir = std::env::temp_dir().join(format!(
            "shift-echo-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&sock_dir).unwrap();
        let sock_path = sock_dir.join("echo.sock");
        let listener = tokio::net::UnixListener::bind(&sock_path).unwrap();

        let bus_task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();

            // 1. Handshake
            let hs_bytes = UnixSocketTransport::recv_message(&mut stream).await.unwrap();
            let hs_msg: Message = serde_json::from_slice(&hs_bytes).unwrap();
            assert_eq!(hs_msg.header.method, "Handshake");
            let hs_ack = Message::method_return(hs_msg.header.message_id, json!({ "ok": true }));
            UnixSocketTransport::send_message(&mut stream, &serde_json::to_vec(&hs_ack).unwrap())
                .await
                .unwrap();

            // 2. RegisterService
            let reg_bytes = UnixSocketTransport::recv_message(&mut stream).await.unwrap();
            let reg_msg: Message = serde_json::from_slice(&reg_bytes).unwrap();
            assert_eq!(reg_msg.header.method, "RegisterService");
            assert_eq!(reg_msg.body["name"], "org.pyxis.Shift");

            let ack = Message::method_return(reg_msg.header.message_id, json!({ "ok": true }));
            UnixSocketTransport::send_message(&mut stream, &serde_json::to_vec(&ack).unwrap())
                .await
                .unwrap();

            async fn round_trip(
                stream: &mut UnixStream,
                method: &str,
                args: Value,
                signals: &mut Vec<String>,
            ) -> Value {
                let req = Message::method_call("org.pyxis.Shift", "org.pyxis.Shift", method, args)
                    .unwrap();
                let req_id = req.header.message_id.clone();
                UnixSocketTransport::send_message(stream, &serde_json::to_vec(&req).unwrap())
                    .await
                    .unwrap();
                loop {
                    let frame = UnixSocketTransport::recv_message(stream).await.unwrap();
                    let msg: Message = serde_json::from_slice(&frame).unwrap();
                    match msg.header.message_type {
                        MessageType::Signal => {
                            signals.push(msg.header.method);
                        }
                        MessageType::MethodReturn
                            if msg.header.reply_to.as_deref() == Some(&req_id) =>
                        {
                            return msg.body;
                        }
                        MessageType::Error if msg.header.reply_to.as_deref() == Some(&req_id) => {
                            panic!("unexpected Error reply for {method}: {}", msg.body);
                        }
                        other => {
                            panic!("unexpected frame {other:?}: {:?}", msg.header);
                        }
                    }
                }
            }

            let mut signals = Vec::new();
            let launched = round_trip(
                &mut stream,
                "LaunchProcess",
                json!({ "app_id": "org.pyxis.notes", "args": "" }),
                &mut signals,
            )
            .await;
            let pid = launched["pid"].as_u64().unwrap() as u32;
            assert_eq!(pid, 1000);

            let listed = round_trip(&mut stream, "ListProcesses", json!({}), &mut signals).await;
            assert_eq!(listed.as_array().unwrap().len(), 1);

            let term = round_trip(
                &mut stream,
                "TerminateProcess",
                json!({ "pid": pid }),
                &mut signals,
            )
            .await;
            assert_eq!(term["exit_code"], 0);

            let listed_after =
                round_trip(&mut stream, "ListProcesses", json!({}), &mut signals).await;
            assert_eq!(listed_after.as_array().unwrap().len(), 0);
            assert!(signals.iter().any(|s| s == "ProcessCreated"));
            assert!(signals.iter().any(|s| s == "ProcessTerminated"));
        });

        let mock = Arc::new(MockUnitManager::new());
        let service = ShiftEchoService::with_unit_manager(mock).unwrap();
        let broker_task = service.start_broker_on(sock_path.clone()).await.unwrap();

        tokio::time::timeout(std::time::Duration::from_secs(5), bus_task)
            .await
            .expect("duplex bus test timed out")
            .unwrap();

        broker_task.abort();
        let _ = std::fs::remove_dir_all(&sock_dir);
    }
}
