//! Echo IPC Daemon - Message Bus Service - FIXED VERSION
//!
//! Properly handles:
//! - Native host handshake with ACK
//! - Connection registration and keep-alive
//! - Message routing with proper responses

use dashmap::DashMap;
use pyxis_echo::{
    handler, services, ForwardRequest, IPCBus, Message, MessageType, UnixSocketTransport,
};
use serde_json::json;
use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::UnixStream;
use tokio::signal;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, error, info, warn};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // `echo-daemon --migrate`: run the data migrations and exit
    // (pyxis-migrate.service, before pyxis-echo.service).
    if std::env::args().any(|a| a == "--migrate") {
        std::process::exit(pyxis_echo::migrations::run_cli());
    }

    // Initialize logging
    pyxis_echo::log::init();

    info!("🔗 Echo IPC Bus v0.1.0 starting");

    // Determine socket path
    let socket_path = get_socket_path();
    info!("Socket path: {:?}", socket_path);

    // Create Echo IPC bus
    let bus = match IPCBus::new(socket_path).await {
        Ok(b) => Arc::new(b),
        Err(e) => {
            error!("Failed to initialize Echo IPC bus: {}", e);
            return Err(e.into());
        }
    };

    // Start the bus
    if let Err(e) = bus.start().await {
        error!("Failed to start Echo IPC bus: {}", e);
        return Err(e.into());
    }

    info!("✓ Echo IPC bus initialized");
    info!("✓ Service registry ready");
    info!("✓ Message router ready");
    info!("✓ Signal bus ready");

    // Register internal Echo service handlers
    register_internal_handlers(&bus).await?;

    // Register all Pyxis service handlers
    register_all_services(&bus).await?;

    // Start connection handler
    start_connection_handler(bus.clone());

    // Start statistics reporter
    start_statistics_reporter(bus.clone());

    info!("✓ Echo IPC bus ready");
    info!("✓ Listening for service connections");

    // Print startup info
    print_startup_info();

    // Wait for shutdown signal
    shutdown_signal().await;

    info!("🛑 Echo IPC bus shutting down");
    cleanup(&bus).await?;

    Ok(())
}

fn get_socket_path() -> PathBuf {
    let base = match std::env::var("XDG_RUNTIME_DIR") {
        Ok(runtime_dir) => PathBuf::from(runtime_dir),
        Err(_) => PathBuf::from("/tmp"),
    };
    let path = base.join("pyxis");
    std::fs::create_dir_all(&path).ok();
    // Compatibility for one release: a vela built before the rename reads
    // `<runtime>/geckoOS/echo.sock`. Best effort, and never replaces a real  // brand-lint: allow
    // directory or a link that is already there.
    let legacy = base.join("geckoOS");  // brand-lint: allow
    if std::fs::symlink_metadata(&legacy).is_err() {
        let _ = std::os::unix::fs::symlink("pyxis", &legacy);
    }
    path.join("echo.sock")
}

async fn register_internal_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn Error>> {
    info!("Registering internal Echo handlers");

    let bus_clone = bus.clone();

    // Handler for service registration
    bus.register_handler(
        "org.pyxis.Echo",
        "RegisterService",
        handler(move |msg| {
            Box::pin({
                let value = bus_clone.clone();
                async move {
                    let bus = value.clone();

                    let name = msg
                        .body
                        .get("name")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| anyhow::anyhow!("Missing service name"))?;

                    let interface: pyxis_echo::ServiceInterface = serde_json::from_value(
                        msg.body
                            .get("interface")
                            .unwrap_or(&serde_json::json!({}))
                            .clone(),
                    )?;

                    let peer = msg
                        .header
                        .sender
                        .as_deref()
                        .and_then(|id| bus.connection_peer(id));
                    let service_id = bus.register_service(name, interface, peer.as_ref()).await?;

                    if let Some(sender_id) = &msg.header.sender {
                        bus.register_external_service(name, sender_id).await;
                    } else {
                        warn!("RegisterService for '{}' had no sender", name);
                    }

                    Ok(Message::method_return(
                        msg.header.message_id,
                        serde_json::json!({
                            "service_id": service_id,
                            "status": "registered"
                        }),
                    ))
                }
            })
        }),
    )
    .await;

    let bus_clone = bus.clone();

    // Handler for listing services
    bus.register_handler(
        "org.pyxis.Echo",
        "ListServices",
        handler(move |msg| {
            Box::pin({
                let value = bus_clone.clone();
                async move {
                    let bus = value.clone();
                    let services = bus.list_services().await?;

                    let service_list: Vec<_> = services
                        .iter()
                        .map(|s| {
                            serde_json::json!({
                                "service_id": s.service_id,
                                "service_name": s.service_name,
                                "registered_at": s.registered_at,
                            })
                        })
                        .collect();

                    Ok(Message::method_return(
                        msg.header.message_id,
                        serde_json::json!({
                            "services": service_list,
                            "count": services.len()
                        }),
                    ))
                }
            })
        }),
    )
    .await;

    let bus_clone = bus.clone();

    // Handler for getting service info
    bus.register_handler(
        "org.pyxis.Echo",
        "GetServiceInfo",
        handler(move |msg| {
            Box::pin({
                let value = bus_clone.clone();
                async move {
                    let bus = value.clone();
                    let service_name = msg
                        .body
                        .get("service_name")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| anyhow::anyhow!("Missing service_name"))?;

                    let service = bus.get_service(service_name).await?;

                    Ok(Message::method_return(
                        msg.header.message_id,
                        serde_json::json!({
                            "service_id": service.service_id,
                            "service_name": service.service_name,
                            "registered_at": service.registered_at,
                            "interface": service.interface,
                        }),
                    ))
                }
            })
        }),
    )
    .await;

    // NEW: Handler for emitting signals
    let bus_clone = bus.clone();
    bus.register_handler(
        "org.pyxis.Echo",
        "EmitSignal",
        handler(move |msg| {
            Box::pin({
                let value = bus_clone.clone();
                async move {
                    let bus = value.clone();

                    // Extract signal parameters
                    let service_name = msg.header.interface.clone(); // Use interface as service name
                    let signal_name = msg
                        .body
                        .get("signal_name")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| anyhow::anyhow!("Missing signal_name"))?;
                    let args = msg.body.get("args").cloned().unwrap_or_else(|| json!({}));

                    // Create signal message
                    let signal = Message::signal(&service_name, signal_name, args)?;

                    // Broadcast signal to in-process subscribers, then push
                    // it out over every connected socket client too (real
                    // fix, 2026-07-07 -- see IPCBus::broadcast_to_all_connections).
                    bus.signal_bus().broadcast(signal.clone()).await?;
                    bus.broadcast_to_all_connections(&signal).await;

                    info!("Signal emitted: {}.{}", service_name, signal_name);

                    Ok(Message::method_return(
                        msg.header.message_id,
                        json!({
                            "status": "signal_emitted",
                            "signal_name": signal_name
                        }),
                    ))
                }
            })
        }),
    )
    .await;

    info!("✓ Internal handlers registered");

    Ok(())
}

fn start_connection_handler(bus: Arc<IPCBus>) {
    tokio::spawn(async move {
        info!("Connection handler started");
        loop {
            match bus.accept_connection().await {
                Ok((connection_id, stream)) => {
                    info!("New connection: {}", connection_id);
                    let bus_clone = bus.clone();

                    tokio::spawn(async move {
                        if let Err(e) =
                            handle_connection(bus_clone.clone(), connection_id.clone(), stream)
                                .await
                        {
                            error!("Connection {} error: {}", connection_id, e);
                        }

                        // Cleanup connection
                        bus_clone.remove_connection(&connection_id);
                    });
                }
                Err(e) => {
                    error!("Failed to accept connection: {}", e);
                    tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
                }
            }
        }
    });
}

/// A client that has taken nothing for this long is let go. Its queue is full,
/// and everybody else's signals wait behind the one it doesn't take.
const STUCK_CLIENT: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 1 } else { 10 });

async fn write_frame(stream: &mut tokio::net::unix::OwnedWriteHalf, data: &[u8]) -> anyhow::Result<()> {
    tokio::time::timeout(STUCK_CLIENT, UnixSocketTransport::send_message(stream, data))
        .await
        .map_err(|_| anyhow::anyhow!("the client stopped reading"))?
}

/// How long a call may hold up the rest of its connection.
const SLOW_CALL: std::time::Duration = std::time::Duration::from_millis(100);
/// Slow calls one connection may have out at a time.
const MAX_SLOW_CALLS: usize = 32;

async fn handle_connection(
    bus: Arc<IPCBus>,
    connection_id: String,
    stream: UnixStream,
) -> Result<(), Box<dyn Error>> {
    info!("Handling connection: {}", connection_id);

    // Channel used by other connections to send requests to THIS connection (e.g. WM)
    let (forward_tx, mut forward_rx) = mpsc::channel::<ForwardRequest>(32);
    bus.add_connection_sender(connection_id.clone(), forward_tx);

    // Fire-and-forget channel used to push SIGNAL messages out over THIS
    // connection's socket (see IPCBus::broadcast_to_all_connections's doc
    // comment in lib.rs -- SignalBus::broadcast() alone never reaches
    // remote socket clients, only in-process Rust subscribers).
    let (broadcast_tx, mut broadcast_rx) = mpsc::channel::<Message>(64);
    bus.add_broadcast_sender(connection_id.clone(), broadcast_tx);

    // Replies of held (root-action) and slow calls: they are dispatched in tasks of
    // their own so the connection keeps reading (the shell's Authenticate may
    // arrive on this very connection), and write back through this channel.
    let (held_tx, mut held_rx) = mpsc::channel::<Message>(32);
    let slow_calls = Arc::new(tokio::sync::Semaphore::new(MAX_SLOW_CALLS));
    let mut turns: std::collections::HashMap<(String, String), Arc<tokio::sync::Mutex<()>>> = Default::default();

    // Tracks in-flight forwarded calls that are waiting for a reply from THIS socket
    let pending_replies: Arc<DashMap<String, oneshot::Sender<anyhow::Result<Message>>>> =
        Arc::new(DashMap::new());

    // The socket is read in a task of its own, and the loop below waits on its
    // channel. Reading a frame inside the `select!` was not cancel-safe: a
    // large frame arrives in pieces (an Evo thumbnail reply), and when a signal
    // or a forwarded call won the select part-way through, the bytes read so
    // far were dropped, the next "length" came from the middle of the frame,
    // and the connection was closed. Evo re-registered, and the call waiting on
    // it failed with "Connection task dropped the request". A channel's recv
    // is cancel-safe.
    let (mut read_half, mut stream) = stream.into_split();
    let (frames_tx, mut frames_rx) = mpsc::channel::<anyhow::Result<Vec<u8>>>(32);
    let reader = tokio::spawn(async move {
        loop {
            let frame = UnixSocketTransport::recv_message(&mut read_half).await;
            let failed = frame.is_err();
            if frames_tx.send(frame).await.is_err() || failed {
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
    let mut refused_signal_logged = false;

    loop {
        tokio::select! {
            // CASE 1: Data arriving from the socket (this process -> daemon)
            Some(socket_res) = frames_rx.recv() => {
                let data = match socket_res {
                    Ok(d) => d,
                    Err(e) => {
                        info!("Connection {} closed: {}", connection_id, e);
                        break;
                    }
                };

                // Deserialize message
                let mut message: Message = match serde_json::from_slice(&data) {
                    Ok(msg) => msg,
                    Err(e) => {
                        warn!(
                            "Failed to deserialize message from {}: {}",
                            connection_id, e
                        );
                        continue;
                    }
                };

                message.header.sender = Some(connection_id.clone());

                // Old (`org.pyxis.*`) names become new ones here, before any
                // routing or tier check sees the frame.
                for old in pyxis_echo::legacy_names::rewrite_message(&mut message) {
                    let peer = bus.connection_peer(&connection_id);
                    bus.legacy_names().observe(
                        &connection_id,
                        peer.as_ref(),
                        || {
                            let p = peer.as_ref()?;
                            if p.tier.is_privileged() {
                                None
                            } else {
                                services::AppHost::global().app_id_for_pid(p.pid)
                            }
                            .or_else(|| (p.tier == pyxis_echo::security::Tier::Shell).then(|| "org.pyxis.bloom".to_string()))
                        },
                        &old,
                    );
                }

                debug!(
                    "Received message from {}: type={:?}, dest={}",
                    connection_id, message.header.message_type, message.header.destination
                );
                debug!("overall message {:?}", message);

                match message.header.message_type {
                    MessageType::Handshake => {
                        // ✓ Respond to handshake immediately
                        info!("Handshake received from {}", connection_id);

                        let ack = Message::method_return(
                            message.header.message_id.clone(),
                            json!({ "status": "ok", "version": "1.0.0" }),
                        );

                        let ack_data = serde_json::to_vec(&ack)?;
                        write_frame(&mut stream, &ack_data).await?;

                        info!("Handshake ACK sent to {}", connection_id);
                    }

                    MessageType::Signal => {
                        // Broadcast to in-process subscribers, then push out
                        // over every OTHER connected socket client too (real
                        // fix, 2026-07-07 -- see
                        // IPCBus::broadcast_to_all_connections's doc comment;
                        // this is the path external processes like Evo use,
                        // as opposed to in-process services which go through
                        // IPCBus::emit_signal instead).
                        let daemon_uid = rustix::process::geteuid().as_raw();
                        let allowed = match bus.connection_peer(&connection_id) {
                            Some(p) => pyxis_echo::signal_policy::may_emit(
                                p.uid,
                                daemon_uid,
                                &message.header.interface,
                            ),
                            None => false,
                        };
                        if !allowed {
                            if !refused_signal_logged {
                                refused_signal_logged = true;
                                warn!(
                                    "SECURITY DENY: connection {} (peer {:?}) emitted signal {}.{}; only root may emit on org.pyxis.* (further refusals on this connection not logged)",
                                    connection_id,
                                    bus.connection_peer(&connection_id),
                                    message.header.interface,
                                    message.header.method
                                );
                            }
                            continue;
                        }
                        bus.broadcast_to_all_connections(&message).await;
                        if let Err(e) = bus.signal_bus().broadcast(message).await {
                            error!("Failed to broadcast signal: {}", e);
                        }
                    }

                    MessageType::MethodCall => {
                        let message_id = message.header.message_id.clone();
                        let dest = message.header.destination.clone();

                        let auth_result = match bus.connection_peer(&connection_id) {
                            Some(peer_id) => {
                                let app_id = if peer_id.tier.is_privileged()
                                {
                                    None
                                } else {
                                    services::AppHost::global().app_id_for_pid(peer_id.pid)
                                };
                                let caps = app_id.as_deref().map(|id| {
                                    services::Nova::global()
                                        .declared_permissions(services::Nova::normalize_app_id(id))
                                });
                                let ctx = pyxis_echo::security::AppCallContext {
                                    app_id: app_id.as_deref(),
                                    granted_capabilities: caps.as_deref(),
                                };
                                pyxis_echo::security::check_method_call_with_context(
                                    &peer_id,
                                    &dest,
                                    &message.header.method,
                                    Some(&message.body),
                                    ctx,
                                )
                                .map_err(|reason| (Some(peer_id), reason))
                            }
                            None => Err((None, "unknown peer identity".to_string())),
                        };
                        if let Err((peer_id, reason)) = auth_result {
                            warn!(
                                "SECURITY DENY: peer={:?} {}.{}: {}",
                                peer_id, dest, message.header.method, reason
                            );
                            let err_msg = Message::error(
                                message_id,
                                &format!("Permission denied: {}", reason),
                            );
                            let err_data = serde_json::to_vec(&err_msg)?;
                            write_frame(&mut stream, &err_data).await?;
                            continue;
                        }

                        // Root actions (package install, Wi-Fi, users...): hold the
                        // call until the user answers the shell's dialog. Root peers
                        // never hold.
                        if let Some(peer) = bus.connection_peer(&connection_id) {
                            let resolved = if peer.tier.is_privileged() {
                                None
                            } else {
                                services::AppHost::global().app_id_for_pid(peer.pid)
                            };
                            match hold_decision(
                                peer.tier,
                                resolved.as_deref(),
                                &dest,
                                &message.header.method,
                                &message.body,
                                running_live(),
                            ) {
                                Hold::None => {}
                                Hold::Refuse => {
                                    let err_msg = Message::error(
                                        message_id,
                                        &services::privilege::ActionDenied::Denied
                                            .to_error_json(),
                                    );
                                    let err_data = serde_json::to_vec(&err_msg)?;
                                    write_frame(&mut stream, &err_data).await?;
                                    continue;
                                }
                                Hold::Ask(app_id, req) => {
                                    let bus = bus.clone();
                                    let conn = connection_id.clone();
                                    let tx = held_tx.clone();
                                    let privilege = privilege_service(&bus);
                                    tokio::spawn(async move {
                                        let reply = match privilege.authorize(&app_id, req).await {
                                            Ok(()) => match dispatch_call(&bus, &conn, message).await {
                                                Ok(response) => response,
                                                Err(e) => {
                                                    error!("Method call error: {}", e);
                                                    Message::error(message_id, &format!("Method failed: {}", e))
                                                }
                                            },
                                            Err(denied) => {
                                                Message::error(message_id, &denied.to_error_json())
                                            }
                                        };
                                        let _ = tx.send(reply).await;
                                    });
                                    continue;
                                }
                            }
                        }

                        // Two calls of one method keep their order all the same: the
                        // last volume asked for is the one that stays.
                        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
                        let turn = turns.entry((dest, message.header.method.clone())).or_default().clone();
                        let mut call = Box::pin({
                            let (bus, conn) = (bus.clone(), connection_id.clone());
                            async move {
                                let _turn = turn.lock_owned().await;
                                dispatch_call(&bus, &conn, message).await.unwrap_or_else(|e| {
                                    error!("Method call error: {}", e);
                                    Message::error(message_id, &format!("Method failed: {}", e))
                                })
                            }
                        });
                        // Calls run in the order they came, but one that takes long
                        // (a Wi-Fi scan takes seconds) goes on in a task of its own:
                        // everything else for this client, signals included, waited
                        // behind it. With too many of them out, it is waited for.
                        let reply = match slow_calls.clone().try_acquire_owned() {
                            Err(_) => call.await,
                            Ok(permit) => match tokio::time::timeout(SLOW_CALL, &mut call).await {
                                Ok(reply) => reply,
                                Err(_) => {
                                    let tx = held_tx.clone();
                                    tokio::spawn(async move {
                                        let _ = tx.send(call.await).await;
                                        drop(permit);
                                    });
                                    continue;
                                }
                            },
                        };
                        let data = serde_json::to_vec(&reply)?;
                        write_frame(&mut stream, &data).await?;
                    }

                    MessageType::MethodReturn | MessageType::Error => {
                        // This might be a response for a request that was forwarded TO this connection
                        debug!(
                            "Reply message from {}: type={:?}, id={}",
                            connection_id, message.header.message_type, message.header.message_id
                        );

                        // FIXED: Use reply_to to find original caller
                        let lookup_id = message.header.reply_to.clone()
                            .unwrap_or_else(|| message.header.message_id.clone());

                        if let Some((_msgid, tx)) = pending_replies.remove(&lookup_id) {
                            // Send the full Message back to the origin connection task
                            let _ = tx.send(Ok(message));
                        } else {
                            debug!("No pending reply entry for lookup_id {} on connection {}",
                                lookup_id, connection_id);
                        }

                    }

                    MessageType::Ping => {
                        // Respond with PONG
                        let pong = Message::signal("org.pyxis.Echo", "Pong", json!({}))?;
                        let pong_data = serde_json::to_vec(&pong)?;
                        write_frame(&mut stream, &pong_data).await?;
                        debug!("PONG sent");
                    }

                    _ => {
                        warn!(
                            "Unhandled message type from {}: {:?}",
                            connection_id, message.header.message_type
                        );
                    }
                }
            }

            // CASE 2: Another connection wants this one to handle a call (forwarded request)
            Some(req) = forward_rx.recv() => {
                // Prune already-timed-out/cancelled callers before checking capacity.
                pending_replies.retain(|_, tx| !tx.is_closed());
                let msg_id = req.message.header.message_id.clone();
                if pending_replies.len() >= pyxis_echo::MAX_PENDING_REPLIES {
                    warn!(
                        "Connection {} pending_replies limit ({}) reached; rejecting {}",
                        connection_id,
                        pyxis_echo::MAX_PENDING_REPLIES,
                        msg_id
                    );
                    let _ = req.response_tx.send(Err(anyhow::anyhow!(
                        "Too many pending forwarded calls on connection {}",
                        connection_id
                    )));
                    continue;
                }

                // Store the reply sender keyed by this message_id so we can match the reply later
                pending_replies.insert(msg_id.clone(), req.response_tx);

                // Forward the message over THIS socket to the process on this connection (e.g. WM)
                let data = serde_json::to_vec(&req.message)?;
                if let Err(e) = write_frame(&mut stream, &data).await {
                    // If sending failed, clean up and return error to caller
                    error!("Failed to forward message {} on {}: {}", msg_id, connection_id, e);
                    if let Some((_id, tx)) = pending_replies.remove(&msg_id) {
                        let _ = tx.send(Err(anyhow::anyhow!("Failed to forward message: {}", e)));
                    }
                    break;
                }
            }

            // CASE 2b: a held call finished (answered or refused): write its reply
            Some(reply) = held_rx.recv() => {
                let data = serde_json::to_vec(&reply)?;
                if let Err(e) = write_frame(&mut stream, &data).await {
                    warn!("Failed to send held reply on {}: {}", connection_id, e);
                    break;
                }
            }

            // CASE 3: A SIGNAL was emitted somewhere and needs pushing out
            // over THIS socket (fire-and-forget, no reply expected -- see
            // IPCBus::broadcast_to_all_connections).
            Some(signal_msg) = broadcast_rx.recv() => {
                // An answer goes before the signals that came after it: a terminal's
                // first output means nothing until its id is known.
                while let Ok(reply) = held_rx.try_recv() {
                    let data = serde_json::to_vec(&reply)?;
                    write_frame(&mut stream, &data).await?;
                }
                let data = serde_json::to_vec(&signal_msg)?;
                if let Err(e) = write_frame(&mut stream, &data).await {
                    warn!("Failed to push signal to {}: {}", connection_id, e);
                    break;
                }
            }
        }
    }

    Ok(())
}

/// The one privilege service (the bus-backed instance the privilege handlers
/// use), so held calls and `privilege.Authenticate` share one store and signal.
static PRIVILEGE: std::sync::OnceLock<Arc<services::PrivilegeService>> = std::sync::OnceLock::new();

fn privilege_service(bus: &Arc<IPCBus>) -> Arc<services::PrivilegeService> {
    PRIVILEGE
        .get_or_init(|| Arc::new(services::PrivilegeService::with_bus(bus.clone())))
        .clone()
}

/// What to do with a call that passed the access check.
#[derive(Debug, PartialEq)]
enum Hold {
    /// Dispatch inline.
    None,
    /// Hold until the user answers, as this app id.
    Ask(String, pyxis_echo::actions::ActionRequest),
    /// Refuse at once (an app we cannot name can't be shown in the dialog).
    Refuse,
}

/// Whether this is the install medium's own system, which keeps nothing.
fn running_live() -> bool {
    static LIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LIVE.get_or_init(|| {
        std::fs::read_to_string("/proc/cmdline").is_ok_and(|c| c.split_whitespace().any(|t| t == "pyxis.live=1"))
    })
}

fn hold_decision(
    tier: pyxis_echo::security::Tier,
    resolved_app_id: Option<&str>,
    dest: &str,
    method: &str,
    body: &serde_json::Value,
    live: bool,
) -> Hold {
    use pyxis_echo::security::Tier;
    if tier == Tier::Root {
        return Hold::None;
    }
    let Some(req) = pyxis_echo::actions::action_for(dest, method, body) else {
        return Hold::None;
    };
    // Started from the install stick, the account has no password to ask for,
    // and what it joins or renames is gone at the next start.
    if live && req.action == pyxis_echo::actions::NETWORK_MANAGE && (tier == Tier::Shell || resolved_app_id.is_some()) {
        return Hold::None;
    }
    match tier {
        Tier::Shell => Hold::Ask("org.pyxis.bloom".to_string(), req),
        _ => match resolved_app_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Hold::Ask(id.to_string(), req),
            None => Hold::Refuse,
        },
    }
}

/// Runs a call: a local router handler, else the connection that owns the service.
async fn dispatch_call(
    bus: &Arc<IPCBus>,
    connection_id: &str,
    message: Message,
) -> anyhow::Result<Message> {
    let dest = message.header.destination.clone();
    // First try local/router handlers (internal services)
    if bus.router().has_handler(&dest, &message.header.method) {
        bus.send_message(message).await
    } else if let Some(target_conn_id) = bus.get_connection_for_service(&dest).await {
        // Avoid infinite loop: if this connection already owns the service,
        // treat as not registered instead of re-forwarding to itself.
        if target_conn_id == connection_id {
            Err(anyhow::anyhow!("Service not registered: {}", dest))
        } else {
            // Forward to the external service owner (e.g. WM)
            bus.forward_call(&target_conn_id, message).await
        }
    } else {
        Err(anyhow::anyhow!("Service not registered: {}", dest))
    }
}

fn start_statistics_reporter(bus: Arc<IPCBus>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;
            let connections = bus.connection_count();
            let services = bus.service_count().await.unwrap_or(0);
            info!(
                "Echo IPC Stats - Connections: {}, Services: {}",
                connections, services
            );
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C signal handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install SIGTERM signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received CTRL+C signal");
        }
        _ = terminate => {
            info!("Received SIGTERM signal");
        }
    }
}

async fn cleanup(bus: &Arc<IPCBus>) -> Result<(), Box<dyn Error>> {
    info!("Cleaning up resources...");

    // Emit shutdown signal
    if let Err(e) = bus
        .emit_signal(
            "org.pyxis.Echo",
            "Shutdown",
            serde_json::json!({ "reason": "daemon_shutdown" }),
        )
        .await
    {
        warn!("Failed to emit shutdown signal: {}", e);
    }

    info!("✓ Resources cleaned up");
    Ok(())
}

async fn register_all_services(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering all Pyxis services");

    // ==================== FILESYSTEM SERVICE ====================
    register_filesystem_handlers(bus).await?;

    // ==================== APPHOST SERVICE (lifecycle) ====================
    register_apphost_handlers(bus).await?;

    // ==================== NOVA SERVICE (web-app runtime host) ====================
    register_nova_handlers(bus).await?;

    // ==================== INSTALLER SERVICE (.ipk / opkg) ====================
    register_installer_handlers(bus).await?;

    // ==================== TERMINAL SERVICE (real PTY-backed shell) ====================
    register_terminal_handlers(bus).await?;

    // ==================== SESSION + ACCOUNTS (lock screen) ====================
    // One limiter for both: a wrong `current` in setPassword counts against
    // the same tries as a wrong unlock. Built before power, whose sleep locks.
    let limiter = Arc::new(services::session::Limiter::new());
    let session = Arc::new(services::SessionService::start(services::accounts::Users::system(), limiter.clone()));
    services::SessionService::register_active(&session);
    register_session_handlers(bus, session.clone()).await?;
    register_accounts_handlers(bus, Arc::new(services::AccountsService::system(limiter)), session.clone()).await?;
    register_privilege_handlers(bus, privilege_service(bus)).await?;

    // ==================== POWER SERVICE ====================
    register_power_handlers(bus, session).await?;

    // ==================== SETTINGS SERVICE ====================
    register_settings_handlers(bus).await?;

    // ==================== NETWORK SERVICE ====================
    register_network_handlers(bus).await?;

    // ==================== DEVICEINFO SERVICE ====================
    register_deviceinfo_handlers(bus).await?;

    // ==================== NOTIFICATION SERVICE ====================
    register_notification_handlers(bus).await?;
    register_sound_handlers(bus).await?;
    register_audio_handlers(bus).await?;
    register_media_handlers(bus).await?;

    // ==================== TIME SERVICE ====================
    register_time_handlers(bus).await?;

    // ==================== UPDATE SERVICE ====================
    register_update_handlers(bus).await?;

    // ==================== SETUP SERVICE (installer, first boot) ====================
    register_setup_handlers(bus).await?;

    // ==================== PROCESS SERVICE ====================
    register_process_handlers(bus).await?;

    // ==================== SYSTEM SERVICE ====================
    register_system_handlers(bus).await?;

    // Last, so that whatever it announces can be asked about.
    services::watch::start(bus);

    info!("✓ All services registered successfully");
    Ok(())
}

// ==================== FILESYSTEM SERVICE HANDLERS ====================
async fn register_filesystem_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::filesystem::{FilesystemService, METHODS};
    info!("Registering filesystem service handlers");

    // One handler for every method. FilesystemService::call reads a call's
    // scope before anything else, so no method can skip the confinement an
    // app's calls carry (services/filesystem/scope.rs).
    for &method in METHODS {
        bus.router().register_handler(
            "org.pyxis.filesystem",
            method,
            handler(move |msg| {
                Box::pin(async move {
                    match FilesystemService::call(method, &msg.body).await {
                        Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                        Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                    }
                })
            })
            .into(),
        );
    }

    info!("✓ Filesystem service handlers registered");
    Ok(())
}

/// `org.pyxis.power` `Closing {action}`: the machine is going down
/// ("shutdown" or "reboot"), or null when it turned out not to be. Evo hears it
/// (evo/src/shell/reveal.rs); no app does.
async fn emit_closing(bus: &Arc<IPCBus>, action: Option<&str>) {
    if let Err(e) = bus.emit_signal("org.pyxis.power", "Closing", json!({ "action": action })).await {
        debug!("Closing not sent: {e}");
    }
}

/// The shutdown sound, played to its end (at most 4 s) before the power goes.
/// A missing sound or audio stack only means silence, never a failed
/// shutdown.
async fn play_shutdown_sound() {
    if let Err(e) = services::sound::SoundService::system()
        .play_and_wait("shutdown", std::time::Duration::from_secs(4))
        .await
    {
        debug!("no shutdown sound: {e}");
    }
}

// ==================== SOUND SERVICE HANDLERS ====================
async fn register_sound_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::sound::{SoundService, SOUND_IFACE};
    info!("Registering sound service handlers");

    bus.router().register_handler(
        SOUND_IFACE,
        "play",
        handler(move |msg| {
            Box::pin(async move {
                let name = msg.body.get("name").and_then(|v| v.as_str()).unwrap_or("");
                match SoundService::system().play(name).await {
                    Ok(pid) => Ok(Message::method_return(
                        msg.header.message_id,
                        json!({ "success": true, "name": name, "pid": pid }),
                    )),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        SOUND_IFACE,
        "list",
        handler(move |msg| {
            Box::pin(async move {
                Ok(Message::method_return(
                    msg.header.message_id,
                    json!({ "sounds": SoundService::system().list() }),
                ))
            })
        })
        .into(),
    );

    info!("✓ Sound service handlers registered");
    Ok(())
}

// ==================== MEDIA SERVICE HANDLERS ====================
async fn register_media_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::media::{
        now_ms, MediaCenter, Outcome, MEDIA_IFACE, SIGNAL_COMMAND_REQUESTED,
        SIGNAL_NOW_PLAYING_CHANGED,
    };
    info!("Registering media service handlers");

    fn center() -> std::sync::MutexGuard<'static, MediaCenter> {
        // A panic while holding it leaves plain data; keep serving.
        MediaCenter::global().lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Signal what a call changed: the commands first, so a player that was
    /// taken over hears "pause" before the new one is announced.
    async fn publish(bus: &IPCBus, outcome: Outcome) {
        for command in outcome.commands {
            if let Err(e) = bus
                .emit_signal(MEDIA_IFACE, SIGNAL_COMMAND_REQUESTED, json!(command))
                .await
            {
                warn!("media command signal failed: {e}");
            }
        }
        if outcome.changed {
            let now = center().now_playing();
            if let Err(e) = bus
                .emit_signal(MEDIA_IFACE, SIGNAL_NOW_PLAYING_CHANGED, json!({ "nowPlaying": now }))
                .await
            {
                warn!("media now-playing signal failed: {e}");
            }
        }
    }

    async fn reply(
        bus: &IPCBus,
        message_id: String,
        outcome: anyhow::Result<Outcome>,
    ) -> anyhow::Result<Message> {
        match outcome {
            Ok(outcome) => {
                publish(bus, outcome).await;
                Ok(Message::method_return(message_id, json!({ "success": true })))
            }
            Err(e) => Ok(Message::error(message_id, &format!("{e:#}"))),
        }
    }

    bus.router().register_handler(
        MEDIA_IFACE,
        "getNowPlaying",
        handler(move |msg| {
            Box::pin(async move {
                let now = center().now_playing();
                Ok(Message::method_return(msg.header.message_id, json!({ "nowPlaying": now })))
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        MEDIA_IFACE,
        "update",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let outcome = center().update(&msg.body, now_ms());
                reply(&bus, msg.header.message_id, outcome).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        MEDIA_IFACE,
        "release",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                let outcome = center().release(app_id);
                reply(&bus, msg.header.message_id, Ok(outcome)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        MEDIA_IFACE,
        "command",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let outcome = center().command(&msg.body);
                reply(&bus, msg.header.message_id, outcome).await
            })
        })
        .into(),
    );

    // A player that closes or crashes stops being one.
    let bus_clone = bus.clone();
    bus.subscribe_signal(
        services::APPHOST_IFACE,
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                if matches!(msg.header.method.as_str(), "AppStopped" | "AppCrashed") {
                    if let Some(app_id) = msg.body.get("appId").and_then(|v| v.as_str()) {
                        let outcome = center().release(app_id);
                        publish(&bus, outcome).await;
                    }
                }
                Ok(Message::method_return(msg.header.message_id, json!(null)))
            })
        })
        .into(),
    )
    .await?;

    info!("✓ Media service handlers registered");
    Ok(())
}

// ==================== AUDIO SERVICE HANDLERS ====================
async fn register_audio_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::audio::{
        AudioService, AUDIO_IFACE, SIGNAL_INPUT_CHANGED, SIGNAL_INPUT_VOLUME_CHANGED,
        SIGNAL_OUTPUT_CHANGED, SIGNAL_VOLUME_CHANGED,
    };
    info!("Registering audio service handlers");

    /// Reply with `result`, and on success also signal it under `signal`,
    /// so every open view (the quick-settings slider, Settings) follows
    /// a change made anywhere.
    async fn reply<T: serde::Serialize>(
        bus: &IPCBus,
        message_id: String,
        result: anyhow::Result<T>,
        signal: Option<&str>,
    ) -> anyhow::Result<Message> {
        match result {
            Ok(value) => {
                let value = serde_json::to_value(value)?;
                if let Some(signal) = signal {
                    if let Err(e) = bus.emit_signal(AUDIO_IFACE, signal, value.clone()).await {
                        warn!("audio signal {} failed: {}", signal, e);
                    }
                }
                Ok(Message::method_return(message_id, value))
            }
            Err(e) => Ok(Message::error(message_id, &format!("{e:#}"))),
        }
    }

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "getVolume",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move { reply(&bus, msg.header.message_id, AudioService::volume().await, None).await })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setVolume",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("volume").and_then(|v| v.as_u64()) {
                    Some(volume) => AudioService::set_volume(volume.min(100) as u8).await,
                    None => Err(anyhow::anyhow!("setVolume needs a numeric `volume`, 0-100")),
                };
                if result.is_ok() {
                    services::sound::volume_tick();
                }
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_VOLUME_CHANGED)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setMute",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("muted").and_then(|v| v.as_bool()) {
                    Some(muted) => AudioService::set_mute(muted).await,
                    None => Err(anyhow::anyhow!("setMute needs a boolean `muted`")),
                };
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_VOLUME_CHANGED)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "listOutputs",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = AudioService::outputs().await.map(|outputs| json!({ "outputs": outputs }));
                reply(&bus, msg.header.message_id, result, None).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setDefaultOutput",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("id").and_then(|v| v.as_u64()) {
                    Some(id) => AudioService::set_default_output(id as u32)
                        .await
                        .map(|outputs| json!({ "outputs": outputs })),
                    None => Err(anyhow::anyhow!("setDefaultOutput needs a numeric `id`")),
                };
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_OUTPUT_CHANGED)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "getInputVolume",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                reply(&bus, msg.header.message_id, AudioService::input_volume().await, None).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setInputVolume",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("volume").and_then(|v| v.as_u64()) {
                    Some(volume) => AudioService::set_input_volume(volume.min(100) as u8).await,
                    None => Err(anyhow::anyhow!("setInputVolume needs a numeric `volume`, 0-100")),
                };
                reply(
                    &bus,
                    msg.header.message_id,
                    result,
                    Some(SIGNAL_INPUT_VOLUME_CHANGED),
                )
                .await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setInputMute",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("muted").and_then(|v| v.as_bool()) {
                    Some(muted) => AudioService::set_input_mute(muted).await,
                    None => Err(anyhow::anyhow!("setInputMute needs a boolean `muted`")),
                };
                reply(
                    &bus,
                    msg.header.message_id,
                    result,
                    Some(SIGNAL_INPUT_VOLUME_CHANGED),
                )
                .await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "listInputs",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = AudioService::inputs().await.map(|inputs| json!({ "inputs": inputs }));
                reply(&bus, msg.header.message_id, result, None).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "setDefaultInput",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("id").and_then(|v| v.as_u64()) {
                    Some(id) => AudioService::set_default_input(id as u32)
                        .await
                        .map(|inputs| json!({ "inputs": inputs })),
                    None => Err(anyhow::anyhow!("setDefaultInput needs a numeric `id`")),
                };
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_INPUT_CHANGED)).await
            })
        })
        .into(),
    );

    // The keyboard's volume keys, from Evo. Not in security.rs's table, so
    // only the system may call them; apps set a level instead.
    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "stepVolume",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("step").and_then(|v| v.as_i64()) {
                    Some(step) if step != 0 => AudioService::step_volume(step).await,
                    _ => Err(anyhow::anyhow!("stepVolume needs a whole `step`, in per cent")),
                };
                if result.is_ok() {
                    services::sound::volume_tick();
                }
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_VOLUME_CHANGED)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "toggleMute",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = AudioService::toggle_mute().await;
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_VOLUME_CHANGED)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        AUDIO_IFACE,
        "toggleInputMute",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = AudioService::toggle_input_mute().await;
                reply(&bus, msg.header.message_id, result, Some(SIGNAL_INPUT_VOLUME_CHANGED)).await
            })
        })
        .into(),
    );

    info!("✓ Audio service handlers registered");
    Ok(())
}

// ==================== TIME SERVICE HANDLERS ====================
async fn register_time_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::time::{TimeService, SIGNAL_TIMEZONE_CHANGED, TIME_IFACE};
    info!("Registering time service handlers");

    fn reply<T: serde::Serialize>(message_id: String, result: anyhow::Result<T>) -> anyhow::Result<Message> {
        match result.and_then(|value| Ok(serde_json::to_value(value)?)) {
            Ok(value) => Ok(Message::method_return(message_id, value)),
            Err(e) => Ok(Message::error(message_id, &format!("{e:#}"))),
        }
    }

    bus.router().register_handler(
        TIME_IFACE,
        "getClock",
        handler(move |msg| {
            Box::pin(async move { reply(msg.header.message_id, Ok(TimeService::system().clock())) })
        })
        .into(),
    );

    bus.router().register_handler(
        TIME_IFACE,
        "listTimezones",
        handler(move |msg| {
            Box::pin(async move {
                let result = TimeService::system().list_timezones().map(|timezones| json!({ "timezones": timezones }));
                reply(msg.header.message_id, result)
            })
        })
        .into(),
    );

    bus.router().register_handler(
        TIME_IFACE,
        "getLocation",
        handler(move |msg| {
            Box::pin(async move { reply(msg.header.message_id, Ok(TimeService::system().location())) })
        })
        .into(),
    );

    // Relinks /etc/localtime, then tells every view (Bloom's clock, the
    // wallpaper, Settings) the new zone and offset.
    let bus_clone = bus.clone();
    bus.router().register_handler(
        TIME_IFACE,
        "setTimezone",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let result = match msg.body.get("timezone").and_then(|v| v.as_str()) {
                    Some(zone) => TimeService::system().set_timezone(zone),
                    None => Err(anyhow::anyhow!("setTimezone needs a string `timezone`")),
                };
                if let Ok(change) = &result {
                    let body = serde_json::to_value(change)?;
                    if let Err(e) = bus.emit_signal(TIME_IFACE, SIGNAL_TIMEZONE_CHANGED, body).await {
                        warn!("time signal {} failed: {}", SIGNAL_TIMEZONE_CHANGED, e);
                    }
                }
                reply(msg.header.message_id, result)
            })
        })
        .into(),
    );

    info!("✓ Time service handlers registered");
    Ok(())
}

// ==================== UPDATE SERVICE HANDLERS ====================
/// Look for an update, and tell the user on the desktop when there is a new one.
async fn daily_update_check(bus: &Arc<IPCBus>, update: &Arc<services::update::UpdateService>) {
    let u = update.clone();
    if let Ok(Some(version)) = tokio::task::spawn_blocking(move || u.automatic_check()).await {
        deliver_notification(
            bus,
            &serde_json::json!({
                "appId": "org.pyxis.settings",
                "title": "An update is available",
                "body": format!("Pyxis {version} is ready to download. Open Settings, then Updates."),
                "timeout": 20_000,
            }),
        )
        .await;
    }
}

async fn register_update_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::update::{UpdateService, UPDATE_IFACE};
    info!("Registering update service handlers");

    let signal_bus = bus.clone();
    let update = UpdateService::system(Arc::new(move |name, body| signal_bus.queue_signal(UPDATE_IFACE, name, body)));
    {
        let update = update.clone();
        tokio::task::spawn_blocking(move || update.startup()).await?;
    }

    // Every method blocks (sysupdate, files): run it off the async threads.
    fn register(
        bus: &Arc<IPCBus>,
        update: &Arc<UpdateService>,
        method: &'static str,
        run: fn(&UpdateService, &serde_json::Value) -> anyhow::Result<serde_json::Value>,
    ) {
        let update = update.clone();
        bus.router().register_handler(
            UPDATE_IFACE,
            method,
            handler(move |msg| {
                let update = update.clone();
                Box::pin(async move {
                    let body = msg.body.clone();
                    let result = tokio::task::spawn_blocking(move || run(&update, &body))
                        .await
                        .map_err(|e| anyhow::anyhow!("update task failed: {e}"))
                        .and_then(|r| r);
                    match result {
                        Ok(value) => Ok(Message::method_return(msg.header.message_id, value)),
                        Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                    }
                })
            })
            .into(),
        );
    }
    register(bus, &update, "getState", |u, _| Ok(u.get_state()));
    {
        // `{"automatic": true}`: as the daily check does it, the notification included.
        let (update, notify_bus) = (update.clone(), bus.clone());
        bus.router().register_handler(
            UPDATE_IFACE,
            "check",
            handler(move |msg| {
                let (update, bus) = (update.clone(), notify_bus.clone());
                Box::pin(async move {
                    let result = if msg.body.get("automatic").and_then(|v| v.as_bool()) == Some(true) {
                        daily_update_check(&bus, &update).await;
                        Ok(update.get_state())
                    } else {
                        tokio::task::spawn_blocking(move || update.check())
                            .await
                            .map_err(|e| anyhow::anyhow!("update task failed: {e}"))
                            .and_then(|r| r)
                    };
                    match result {
                        Ok(value) => Ok(Message::method_return(msg.header.message_id, value)),
                        Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                    }
                })
            })
            .into(),
        );
    }
    register(bus, &update, "download", |u, _| u.download());
    register(bus, &update, "getHistory", |u, _| Ok(u.get_history()));
    register(bus, &update, "setChannel", |u, body| {
        match body.get("channel").and_then(|v| v.as_str()) {
            Some(channel) => u.set_channel(channel),
            None => Err(anyhow::anyhow!("setChannel needs a string `channel`")),
        }
    });

    // The daily check: when it is due (a day after the last, counted across
    // restarts), and never within the first minutes after start, which are
    // busy enough. PYXIS_UPDATE_AUTOCHECK=0 turns it off (tests, dev runs).
    if std::env::var("PYXIS_UPDATE_AUTOCHECK").map(|v| v != "0").unwrap_or(true) {
        let (update, bus) = (update.clone(), bus.clone());
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
            loop {
                let wait = update.seconds_until_due();
                if wait > 0 {
                    tokio::time::sleep(std::time::Duration::from_secs(wait.min(3600))).await;
                    continue;
                }
                daily_update_check(&bus, &update).await;
                // Whatever the outcome, not again for an hour (a failed check
                // leaves last_check alone, so it is retried then).
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
            }
        });
    }

    info!("✓ Update service handlers registered");
    Ok(())
}

// ==================== SETUP SERVICE HANDLERS ====================
async fn register_setup_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::setup::{SetupService, SETUP_IFACE};
    info!("Registering setup service handlers");

    let signal_bus = bus.clone();
    let setup = SetupService::system(Arc::new(move |name, body| signal_bus.queue_signal(SETUP_IFACE, name, body)));

    // Every method blocks (lsblk, files, password hashing): off the async
    // threads. `install` returns at once; its work has a thread of its own.
    fn register(
        bus: &Arc<IPCBus>,
        setup: &Arc<SetupService>,
        method: &'static str,
        run: fn(&Arc<SetupService>, &serde_json::Value) -> anyhow::Result<serde_json::Value>,
    ) {
        let setup = setup.clone();
        bus.router().register_handler(
            SETUP_IFACE,
            method,
            handler(move |msg| {
                let setup = setup.clone();
                Box::pin(async move {
                    let body = msg.body.clone();
                    let result = tokio::task::spawn_blocking(move || run(&setup, &body))
                        .await
                        .map_err(|e| anyhow::anyhow!("setup task failed: {e}"))
                        .and_then(|r| r);
                    match result {
                        Ok(value) => Ok(Message::method_return(msg.header.message_id, value)),
                        Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                    }
                })
            })
            .into(),
        );
    }
    register(bus, &setup, "getMode", |s, _| Ok(s.get_mode()));
    register(bus, &setup, "listDisks", |s, _| s.list_disks());
    register(bus, &setup, "listKeyboards", |s, _| s.list_keyboards());
    register(bus, &setup, "listLanguages", |s, _| s.list_languages());
    register(bus, &setup, "install", |s, body| s.install(body));
    register(bus, &setup, "createAccount", |s, body| s.create_account(body));

    info!("✓ Setup service handlers registered");
    Ok(())
}

// ==================== SESSION SERVICE HANDLERS ====================

/// Lock the session and tell every client (Evo above all). Also what
/// `power.sleep` calls. The state change and its signal go out together under
/// the session's gate, so their order is their `seq`s' order.
async fn lock_session(bus: &IPCBus, session: &services::SessionService) {
    use services::session::{SESSION_IFACE, SIGNAL_LOCK_CHANGED};
    let _gate = session.change_gate().await;
    let change = session.lock();
    if let Err(e) = bus.emit_signal(SESSION_IFACE, SIGNAL_LOCK_CHANGED, change.signal_body()).await {
        warn!("session signal {} failed: {}", SIGNAL_LOCK_CHANGED, e);
    }
}

async fn register_privilege_handlers(
    bus: &Arc<IPCBus>,
    privilege: Arc<services::PrivilegeService>,
) -> Result<(), Box<dyn std::error::Error>> {
    use services::privilege::PRIVILEGE_SERVICE;
    info!("Registering privilege service handlers");

    for method in [
        "Request",
        "request",
        "Authenticate",
        "authenticate",
        "Dismiss",
        "dismiss",
        "Revoke",
        "revoke",
        "GetState",
        "getState",
    ] {
        let priv_svc = privilege.clone();
        let method_name = method;
        bus.router().register_handler(
            PRIVILEGE_SERVICE,
            method_name,
            handler(move |msg| {
                let svc = priv_svc.clone();
                Box::pin(async move {
                    let res = if matches!(method_name, "Authenticate" | "authenticate") {
                        let body = msg.body.clone();
                        tokio::task::spawn_blocking(move || svc.call(method_name, &body))
                            .await
                            .map_err(|e| anyhow::anyhow!("privilege authenticate task failed: {e}"))
                            .and_then(|r| r)
                    } else {
                        svc.call(method_name, &msg.body)
                    };
                    match res {
                        Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                        Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                    }
                })
            })
            .into(),
        );
    }

    info!("✓ Privilege service handlers registered");
    Ok(())
}

async fn register_session_handlers(
    bus: &Arc<IPCBus>,
    session: Arc<services::SessionService>,
) -> Result<(), Box<dyn std::error::Error>> {
    use services::session::{
        METHOD_GET_STATE, METHOD_LOCK, METHOD_LOGOUT, METHOD_SWITCH_USER, METHOD_UNLOCK,
        SESSION_IFACE, SIGNAL_LOCK_CHANGED, SIGNAL_UNLOCK_FAILED,
    };
    info!("Registering session service handlers");

    // lock {} -> {locked: true}
    let (bus_clone, session_clone) = (bus.clone(), session.clone());
    bus.router().register_handler(
        SESSION_IFACE,
        METHOD_LOCK,
        handler(move |msg| {
            let (bus, session) = (bus_clone.clone(), session_clone.clone());
            Box::pin(async move {
                lock_session(&bus, &session).await;
                Ok(Message::method_return(msg.header.message_id, json!({ "locked": true })))
            })
        })
        .into(),
    );

    // logout {} -> {ok: true, locked: true, closed_apps: usize}
    let (bus_clone, session_clone) = (bus.clone(), session.clone());
    bus.router().register_handler(
        SESSION_IFACE,
        METHOD_LOGOUT,
        handler(move |msg| {
            let (bus, session) = (bus_clone.clone(), session_clone.clone());
            Box::pin(async move {
                let closed_apps = services::AppHost::global()
                    .close_all_for_shutdown(std::time::Duration::from_millis(500));
                let _gate = session.change_gate().await;
                let change = session.logout();
                if let Err(e) = bus
                    .emit_signal(SESSION_IFACE, SIGNAL_LOCK_CHANGED, change.signal_body())
                    .await
                {
                    warn!("session signal {} failed: {}", SIGNAL_LOCK_CHANGED, e);
                }
                Ok(Message::method_return(
                    msg.header.message_id,
                    json!({ "ok": true, "locked": true, "closed_apps": closed_apps }),
                ))
            })
        })
        .into(),
    );

    // switchUser {user} -> {ok: true, locked: true, user}
    let (bus_clone, session_clone) = (bus.clone(), session.clone());
    bus.router().register_handler(
        SESSION_IFACE,
        METHOD_SWITCH_USER,
        handler(move |msg| {
            let (bus, session) = (bus_clone.clone(), session_clone.clone());
            Box::pin(async move {
                let Some(user) = msg.body.get("user").and_then(|v| v.as_str()).map(str::to_owned) else {
                    return Ok(Message::error(msg.header.message_id, "switchUser needs a string `user`"));
                };
                let _gate = session.change_gate().await;
                match session.switch_user(&user) {
                    Ok(change) => {
                        services::privilege::revoke_all("session_locked");
                        if let Err(e) = bus
                            .emit_signal(SESSION_IFACE, SIGNAL_LOCK_CHANGED, change.signal_body())
                            .await
                        {
                            warn!("session signal {} failed: {}", SIGNAL_LOCK_CHANGED, e);
                        }
                        Ok(Message::method_return(
                            msg.header.message_id,
                            json!({ "ok": true, "locked": true, "user": user }),
                        ))
                    }
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // unlock {password, user?} -> {ok: true} | {ok: false, reason, attempts_left, retry_at_ms}.
    // A refusal is a normal answer. The password is checked on a blocking
    // thread (crypt is slow on purpose), and never logged: see
    // Message::body_is_secret.
    let (bus_clone, session_clone) = (bus.clone(), session.clone());
    bus.router().register_handler(
        SESSION_IFACE,
        METHOD_UNLOCK,
        handler(move |msg| {
            let (bus, session) = (bus_clone.clone(), session_clone.clone());
            Box::pin(async move {
                let Some(password) = msg.body.get("password").and_then(|v| v.as_str()).map(str::to_owned) else {
                    return Ok(Message::error(msg.header.message_id, "unlock needs a string `password`"));
                };
                let user = msg.body.get("user").and_then(|v| v.as_str()).map(str::to_owned);
                let checking = session.clone();
                let check = tokio::task::spawn_blocking(move || {
                    checking.check_password_for(user.as_deref(), &password)
                })
                .await
                .map_err(|e| anyhow::anyhow!("password check task failed: {e}"))
                .and_then(|checked| checked);
                match check {
                    Ok(check) => {
                        if check == services::session::Check::Granted {
                            let _gate = session.change_gate().await;
                            let change = session.set_locked(false);
                            if let Err(e) = bus.emit_signal(SESSION_IFACE, SIGNAL_LOCK_CHANGED, change.signal_body()).await {
                                warn!("session signal {} failed: {}", SIGNAL_LOCK_CHANGED, e);
                            }
                        } else if let Some(body) = check.failed_signal() {
                            if let Err(e) = bus.emit_signal(SESSION_IFACE, SIGNAL_UNLOCK_FAILED, body).await {
                                warn!("session signal {} failed: {}", SIGNAL_UNLOCK_FAILED, e);
                            }
                        }
                        Ok(Message::method_return(msg.header.message_id, check.reply()))
                    }
                    // An unreadable shadow refuses; it never unlocks.
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // getState {}
    bus.router().register_handler(
        SESSION_IFACE,
        METHOD_GET_STATE,
        handler(move |msg| {
            let session = session.clone();
            Box::pin(async move {
                match session.state() {
                    Ok(state) => Ok(Message::method_return(msg.header.message_id, state)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Session service handlers registered");
    Ok(())
}

// ==================== ACCOUNTS SERVICE HANDLERS ====================
async fn register_accounts_handlers(
    bus: &Arc<IPCBus>,
    accounts: Arc<services::AccountsService>,
    session: Arc<services::SessionService>,
) -> Result<(), Box<dyn std::error::Error>> {
    use services::accounts::{
        METHOD_CREATE, METHOD_DELETE, METHOD_LIST, METHOD_SET_PASSWORD, METHOD_SET_PROFILE,
        ACCOUNTS_IFACE,
    };
    info!("Registering accounts service handlers");

    fn reply(message_id: String, result: anyhow::Result<serde_json::Value>) -> anyhow::Result<Message> {
        match result {
            Ok(value) => Ok(Message::method_return(message_id, value)),
            Err(e) => Ok(Message::error(message_id, &format!("{e:#}"))),
        }
    }

    let accounts_clone = accounts.clone();
    bus.router().register_handler(
        ACCOUNTS_IFACE,
        METHOD_LIST,
        handler(move |msg| {
            let accounts = accounts_clone.clone();
            Box::pin(async move { reply(msg.header.message_id, accounts.list()) })
        })
        .into(),
    );

    let accounts_clone = accounts.clone();
    bus.router().register_handler(
        ACCOUNTS_IFACE,
        METHOD_CREATE,
        handler(move |msg| {
            let accounts = accounts_clone.clone();
            Box::pin(async move {
                let body = msg.body;
                let result = tokio::task::spawn_blocking(move || accounts.create(&body))
                    .await
                    .map_err(|e| anyhow::anyhow!("create account task failed: {e}"))
                    .and_then(|result| result);
                reply(msg.header.message_id, result)
            })
        })
        .into(),
    );

    let (accounts_clone, session_clone) = (accounts.clone(), session.clone());
    bus.router().register_handler(
        ACCOUNTS_IFACE,
        METHOD_DELETE,
        handler(move |msg| {
            let (accounts, session) = (accounts_clone.clone(), session_clone.clone());
            Box::pin(async move {
                let active = session.active_user();
                reply(msg.header.message_id, accounts.delete(&msg.body, &active))
            })
        })
        .into(),
    );

    let accounts_clone = accounts.clone();
    bus.router().register_handler(
        ACCOUNTS_IFACE,
        METHOD_SET_PROFILE,
        handler(move |msg| {
            let accounts = accounts_clone.clone();
            Box::pin(async move { reply(msg.header.message_id, accounts.set_profile(&msg.body)) })
        })
        .into(),
    );

    // setPassword runs crypt and a child process, so off the runtime's
    // threads. The body holds passwords and is never logged.
    bus.router().register_handler(
        ACCOUNTS_IFACE,
        METHOD_SET_PASSWORD,
        handler(move |msg| {
            let accounts = accounts.clone();
            Box::pin(async move {
                let body = msg.body;
                let result = tokio::task::spawn_blocking(move || accounts.set_password(&body))
                    .await
                    .map_err(|e| anyhow::anyhow!("setPassword task failed: {e}"))
                    .and_then(|result| result);
                reply(msg.header.message_id, result)
            })
        })
        .into(),
    );

    info!("✓ Accounts service handlers registered");
    Ok(())
}

// ==================== POWER SERVICE HANDLERS ====================
async fn register_power_handlers(
    bus: &Arc<IPCBus>,
    session: Arc<services::SessionService>,
) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering power service handlers");

    // shutdown
    let shutdown_bus = bus.clone();
    bus.router().register_handler(
        "org.pyxis.power",
        "shutdown",
        handler(move |msg| {
            let bus = shutdown_bus.clone();
            Box::pin(async move {
                let delay = msg.body.get("delay").and_then(|v| v.as_u64());
                // Evo draws the desktop away before any app is closed.
                if delay.unwrap_or(0) == 0 {
                    emit_closing(&bus, Some("shutdown")).await;
                }
                play_shutdown_sound().await;
                match services::power::PowerService::shutdown(delay) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => {
                        emit_closing(&bus, None).await;
                        Ok(Message::error(msg.header.message_id, &format!("{e:#}")))
                    }
                }
            })
        })
        .into(),
    );

    // reboot
    let reboot_bus = bus.clone();
    bus.router().register_handler(
        "org.pyxis.power",
        "reboot",
        handler(move |msg| {
            let bus = reboot_bus.clone();
            Box::pin(async move {
                let delay = msg.body.get("delay").and_then(|v| v.as_u64());
                // Evo draws the desktop away before any app is closed.
                if delay.unwrap_or(0) == 0 {
                    emit_closing(&bus, Some("reboot")).await;
                }
                play_shutdown_sound().await;
                match services::power::PowerService::reboot(delay) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => {
                        emit_closing(&bus, None).await;
                        Ok(Message::error(msg.header.message_id, &format!("{e:#}")))
                    }
                }
            })
        })
        .into(),
    );

    // sleep: locks first when `pyxis.lock.onSleep` is set (true until the
    // user turns it off), in-process, so the lock is on before the kernel
    // freezes anything and the screen is locked when it wakes.
    let sleep_bus = bus.clone();
    bus.router().register_handler(
        "org.pyxis.power",
        "sleep",
        handler(move |msg| {
            let bus = sleep_bus.clone();
            let session = session.clone();
            Box::pin(async move {
                let lock_first = match services::SettingsService::get(services::session::LOCK_ON_SLEEP_SETTING) {
                    Ok(value) => value.as_bool().unwrap_or(true),
                    Err(e) => {
                        // Can't tell: lock, the safe way to be wrong.
                        warn!("power.sleep: can't read {}: {e:#}; locking", services::session::LOCK_ON_SLEEP_SETTING);
                        true
                    }
                };
                if lock_first {
                    lock_session(&bus, &session).await;
                    // Give Evo a moment to draw the lock before the freeze.
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                }
                match services::power::PowerService::sleep() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // wake
    bus.router().register_handler(
        "org.pyxis.power",
        "wake",
        handler(move |msg| {
            Box::pin(async move {
                match services::power::PowerService::wake() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // getBatteryStatus
    bus.router().register_handler(
        "org.pyxis.power",
        "getBatteryStatus",
        handler(move |msg| {
            Box::pin(async move {
                match services::power::PowerService::get_battery_status() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // setScreenBrightness
    bus.router().register_handler(
        "org.pyxis.power",
        "setScreenBrightness",
        handler(move |msg| {
            Box::pin(async move {
                let brightness = msg
                    .body
                    .get("brightness")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(50) as u32;
                match services::power::PowerService::set_screen_brightness(brightness) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // getScreenBrightness
    bus.router().register_handler(
        "org.pyxis.power",
        "getScreenBrightness",
        handler(move |msg| {
            Box::pin(async move {
                match services::power::PowerService::get_screen_brightness() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // setScreenTimeout
    bus.router().register_handler(
        "org.pyxis.power",
        "setScreenTimeout",
        handler(move |msg| {
            Box::pin(async move {
                let timeout = msg
                    .body
                    .get("timeout")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300);
                match services::power::PowerService::set_screen_timeout(timeout) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // getScreenTimeout
    bus.router().register_handler(
        "org.pyxis.power",
        "getScreenTimeout",
        handler(move |msg| {
            Box::pin(async move {
                match services::power::PowerService::get_screen_timeout() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Power service handlers registered");
    Ok(())
}

// ==================== SETTINGS SERVICE HANDLERS ====================
async fn register_settings_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    use services::settings::{Outcome, SettingsService, SETTINGS_IFACE, SIGNAL_SETTING_CHANGED};
    info!("Registering settings service handlers");

    /// Reply to a write, and on success signal `SettingChanged` once per key
    /// it changed. The Settings app and the shell are different origins, so
    /// this signal is how a change made in one reaches the other live.
    ///
    /// The write waits for the disk, so it runs off the threads that answer
    /// calls: on a USB stick one saved setting used to hold up everyone's
    /// calls for 200 to 400 ms.
    async fn reply_write(
        bus: &IPCBus,
        message_id: String,
        write: impl FnOnce() -> anyhow::Result<Outcome> + Send + 'static,
    ) -> anyhow::Result<Message> {
        match tokio::task::spawn_blocking(write).await? {
            Ok(outcome) => {
                for change in &outcome.changes {
                    if let Err(e) = bus.emit_signal(SETTINGS_IFACE, SIGNAL_SETTING_CHANGED, change.signal_body()).await {
                        warn!("settings signal for {} failed: {}", change.key, e);
                    }
                }
                Ok(Message::method_return(message_id, outcome.reply))
            }
            Err(e) => Ok(Message::error(message_id, &format!("{e:#}"))),
        }
    }

    bus.router().register_handler(
        SETTINGS_IFACE,
        "get",
        handler(move |msg| {
            Box::pin(async move {
                let key = msg.body.get("key").and_then(|v| v.as_str()).unwrap_or("");
                match SettingsService::get(key) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        SETTINGS_IFACE,
        "set",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let key = msg.body.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let value = msg.body.get("value").cloned().unwrap_or_default();
                reply_write(&bus, msg.header.message_id, move || SettingsService::set(&key, value)).await
            })
        })
        .into(),
    );

    bus.router().register_handler(
        SETTINGS_IFACE,
        "getAll",
        handler(move |msg| {
            Box::pin(async move {
                match SettingsService::get_all() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        SETTINGS_IFACE,
        "delete",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let key = msg.body.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
                reply_write(&bus, msg.header.message_id, move || SettingsService::delete(&key)).await
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        SETTINGS_IFACE,
        "clear",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move { reply_write(&bus, msg.header.message_id, SettingsService::clear).await })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        SETTINGS_IFACE,
        "reset",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move { reply_write(&bus, msg.header.message_id, SettingsService::reset).await })
        })
        .into(),
    );

    info!("✓ Settings service handlers registered");
    Ok(())
}

// ==================== NETWORK SERVICE HANDLERS ====================
async fn register_network_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering network service handlers");

    bus.router().register_handler(
        "org.pyxis.network",
        "getStatus",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::get_status() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "getType",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::get_type() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "getInterfaces",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::get_interfaces() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "getIPAddress",
        handler(move |msg| {
            Box::pin(async move {
                let iface = msg.body.get("interface").and_then(|v| v.as_str());
                match services::network::NetworkService::get_ip_address(iface) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "getGateway",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::get_gateway() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "getDNS",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::get_dns() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "scanWifi",
        handler(move |msg| {
            Box::pin(async move {
                match tokio::task::spawn_blocking(services::network::NetworkService::scan_wifi).await? {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "connectWifi",
        handler(move |msg| {
            Box::pin(async move {
                let ssid = msg.body.get("ssid").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let password = msg.body.get("password").and_then(|v| v.as_str()).map(str::to_string);
                let hidden = msg.body.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false);
                match tokio::task::spawn_blocking(move || {
                    services::network::NetworkService::connect_wifi(&ssid, password.as_deref(), hidden)
                })
                .await?
                {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "disconnectWifi",
        handler(move |msg| {
            Box::pin(async move {
                match services::network::NetworkService::disconnect_wifi() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "setInterfaceEnabled",
        handler(move |msg| {
            Box::pin(async move {
                let iface = msg.body.get("interface").and_then(|v| v.as_str()).unwrap_or("");
                let Some(enabled) = msg.body.get("enabled").and_then(|v| v.as_bool()) else {
                    return Ok(Message::error(
                        msg.header.message_id,
                        "setInterfaceEnabled needs boolean `enabled`",
                    ));
                };
                match services::network::NetworkService::set_interface_enabled(iface, enabled) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "setDNS",
        handler(move |msg| {
            Box::pin(async move {
                let nameservers: Vec<String> = msg
                    .body
                    .get("nameservers")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                match services::network::NetworkService::set_dns(&nameservers) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.network",
        "setHostname",
        handler(move |msg| {
            Box::pin(async move {
                let hostname = msg.body.get("hostname").and_then(|v| v.as_str()).unwrap_or("");
                match services::network::NetworkService::set_hostname(hostname) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Network service handlers registered");
    Ok(())
}

// ==================== DEVICEINFO SERVICE HANDLERS ====================
async fn register_deviceinfo_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering deviceinfo service handlers");

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getOS",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_os() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getKernel",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_kernel() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getModel",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_model() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getManufacturer",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_manufacturer() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getSerial",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_serial() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getHardware",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_hardware() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getUUID",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_uuid() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getHostname",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_hostname() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getMemoryInfo",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_memory_info() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getStorageInfo",
        handler(move |msg| {
            Box::pin(async move {
                let mount = msg.body.get("mount").and_then(|v| v.as_str());
                match services::deviceinfo::DeviceInfoService::get_storage_info(mount) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.deviceInfo",
        "getCPUInfo",
        handler(move |msg| {
            Box::pin(async move {
                match services::deviceinfo::DeviceInfoService::get_cpu_info() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ DeviceInfo service handlers registered");
    Ok(())
}

// ==================== NOTIFICATION SERVICE HANDLERS ====================
/// Every change is signalled, so a shell never has to poll: Bloom draws its toast from
/// `NotificationShown`, and every open view of the centre drops an entry on
/// `NotificationClosed`. A signal that fails to send is logged, not returned: the store
/// already changed, and the caller's `show` did succeed.
async fn notify_signal(bus: &IPCBus, name: &str, payload: serde_json::Value) {
    if let Err(e) = bus.emit_signal(services::notification::NOTIFICATION_IFACE, name, payload).await {
        warn!("notification signal {} failed: {}", name, e);
    }
}

/// The notification sound follows the toast's rules (Bloom's NotificationToasts): a
/// low-urgency notification is silent, Do Not Disturb silences the rest, and a critical
/// one sounds regardless.
fn notification_should_sound(n: &services::notification::Notification) -> bool {
    use services::notification::Urgency;
    match n.urgency {
        Urgency::Low => false,
        Urgency::Critical => true,
        Urgency::Normal => !services::SettingsService::get("pyxis.dnd")
            .ok()
            .and_then(|v| v["value"].as_bool())
            .unwrap_or(false),
    }
}

/// Store a notification, sound it and show it: an app's, or Echo's own.
async fn deliver_notification(bus: &IPCBus, params: &serde_json::Value) -> services::notification::Notification {
    let notification = services::notification::NotificationStore::global().show(params);
    if notification_should_sound(&notification) {
        // One delivery, one cue. Callers cannot supply arbitrary sound paths.
        let cue = match notification.app_id.as_deref() {
            Some("org.pyxis.tasks") => "task",
            Some("org.pyxis.email") => "email",
            Some("org.pyxis.messaging") => "im-text",
            _ => "notification",
        };
        if let Err(e) = services::sound::SoundService::system().play(cue).await {
            debug!("no notification sound: {e}");
        }
    }
    notify_signal(bus, services::notification::SIGNAL_SHOWN, serde_json::json!({ "notification": notification })).await;
    notification
}

async fn register_notification_handlers(
    bus: &Arc<IPCBus>,
) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering notification service handlers");

    use services::notification::{NotificationStore, NOTIFICATION_IFACE, SIGNAL_CLOSED};

    let bus_clone = bus.clone();
    bus.router().register_handler(
        NOTIFICATION_IFACE,
        "show",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let notification = deliver_notification(&bus, &msg.body).await;
                let value = serde_json::to_value(&notification)?;
                Ok(Message::method_return(
                    msg.header.message_id,
                    serde_json::json!({
                        "success": true,
                        "notificationId": notification.id,
                        "notification": value,
                    }),
                ))
            })
        })
        .into(),
    );

    bus.router().register_handler(
        NOTIFICATION_IFACE,
        "list",
        handler(move |msg| {
            Box::pin(async move {
                let notifications = NotificationStore::global().list();
                Ok(Message::method_return(
                    msg.header.message_id,
                    serde_json::json!({ "notifications": notifications }),
                ))
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        NOTIFICATION_IFACE,
        "close",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                // `notificationId` is what the SDK sends; `id` is what the
                // entries themselves carry, so accept that too.
                let id = msg
                    .body
                    .get("notificationId")
                    .or_else(|| msg.body.get("id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned();
                let closed = NotificationStore::global().close(&id);
                if closed {
                    notify_signal(&bus, SIGNAL_CLOSED, serde_json::json!({ "notificationId": id })).await;
                }
                Ok(Message::method_return(
                    msg.header.message_id,
                    serde_json::json!({ "success": closed, "notificationId": id }),
                ))
            })
        })
        .into(),
    );

    let bus_clone = bus.clone();
    bus.router().register_handler(
        NOTIFICATION_IFACE,
        "closeAll",
        handler(move |msg| {
            let bus = bus_clone.clone();
            Box::pin(async move {
                let ids = NotificationStore::global().close_all();
                for id in &ids {
                    notify_signal(&bus, SIGNAL_CLOSED, serde_json::json!({ "notificationId": id })).await;
                }
                Ok(Message::method_return(
                    msg.header.message_id,
                    serde_json::json!({ "success": true, "closed": ids.len() }),
                ))
            })
        })
        .into(),
    );

    info!("✓ Notification service handlers registered");
    Ok(())
}

// ==================== PROCESS SERVICE HANDLERS ====================
async fn register_process_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering process service handlers");

    bus.router().register_handler(
        "org.pyxis.process",
        "spawn",
        handler(move |msg| {
            Box::pin(async move {
                let command = msg
                    .body
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = msg.body.get("args").and_then(|v| v.as_array()).map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(|s| s.to_string())
                        .collect()
                });
                let options = msg.body.get("options").cloned();
                match services::process::ProcessService::spawn(command, args, options) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.process",
        "kill",
        handler(move |msg| {
            Box::pin(async move {
                let pid = msg.body.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let signal = msg.body.get("signal").and_then(|v| v.as_str());
                match services::process::ProcessService::kill(pid, signal) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.process",
        "killGroup",
        handler(move |msg| {
            Box::pin(async move {
                let pgid = msg.body.get("pgid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let signal = msg.body.get("signal").and_then(|v| v.as_str());
                match services::process::ProcessService::kill_group(pgid, signal) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.process",
        "list",
        handler(move |msg| {
            Box::pin(async move {
                match services::process::ProcessService::list() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.process",
        "getInfo",
        handler(move |msg| {
            Box::pin(async move {
                let pid = msg.body.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                match services::process::ProcessService::get_info(pid) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Process service handlers registered");
    Ok(())
}

// ==================== SYSTEM SERVICE HANDLERS ====================
//
// `org.pyxis.system` is the destination the compiled-in Gecko bridge has
// always pointed its two top-level methods at --
// `window.pyxis.getSystemInfo()` and `.listServices()`, see
// gecko/patches/pyxis/toolkit/actors/PyxisBridgeChild.sys.mjs -- with
// nothing registered here to answer them, so both failed with
// "Service not registered: org.pyxis.system" while every other namespace
// on that object worked. The method names below are spelled exactly as the
// bridge sends them (camelCase, matching filesystem/power/deviceInfo rather
// than nova's PascalCase); changing their case here silently breaks the
// bridge again.
async fn register_system_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering system service handlers");

    bus.router().register_handler(
        "org.pyxis.system",
        "getInfo",
        handler(move |msg| {
            Box::pin(async move {
                match services::system::SystemService::get_info() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    bus.router().register_handler(
        "org.pyxis.system",
        "ping",
        handler(move |msg| {
            Box::pin(async move {
                Ok(Message::method_return(
                    msg.header.message_id,
                    services::system::SystemService::ping(),
                ))
            })
        })
        .into(),
    );

    // Unlike every other handler in this file, listServices has to read bus
    // state (the router's handler table plus the registry), so it captures
    // the bus the way register_internal_handlers' ListServices does.
    let bus_for_list = bus.clone();
    bus.router().register_handler(
        "org.pyxis.system",
        "listServices",
        handler(move |msg| {
            let bus = bus_for_list.clone();
            Box::pin(async move {
                match services::system::SystemService::list_services(&bus).await {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ System service handlers registered");
    Ok(())
}

// ==================== APPHOST SERVICE HANDLERS ====================
async fn register_apphost_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering appHost service handlers");

    // Wire the bus into the global AppHost so lifecycle transitions can
    // emit signals on the `org.pyxis.appHost` interface.
    services::AppHost::global().set_bus(bus.clone());
    // Start the SIGCHLD reaper so process exits map to AppStopped/AppCrashed
    // signals automatically. Idempotent.
    services::AppHost::global().start_child_reaper();

    // LaunchApp(appId, params?) -> AppSession
    bus.router().register_handler(
        "org.pyxis.appHost",
        "LaunchApp",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                let params = msg.body.get("params").cloned();
                match services::AppHost::global().launch_json(app_id, params) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // CloseApp(sessionId) -> AppSession
    bus.router().register_handler(
        "org.pyxis.appHost",
        "CloseApp",
        handler(move |msg| {
            Box::pin(async move {
                let sid = msg
                    .body
                    .get("sessionId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::AppHost::global().close_json(sid) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // KillApp(sessionId) -> AppSession
    bus.router().register_handler(
        "org.pyxis.appHost",
        "KillApp",
        handler(move |msg| {
            Box::pin(async move {
                let sid = msg
                    .body
                    .get("sessionId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::AppHost::global().kill_json(sid) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // RestartApp(sessionId) -> AppSession
    bus.router().register_handler(
        "org.pyxis.appHost",
        "RestartApp",
        handler(move |msg| {
            Box::pin(async move {
                let sid = msg
                    .body
                    .get("sessionId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::AppHost::global().restart_json(sid) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // ListApps() -> { apps: [...] }
    bus.router().register_handler(
        "org.pyxis.appHost",
        "ListApps",
        handler(move |msg| {
            Box::pin(async move {
                match services::AppHost::global().list_apps_json() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // ListRunningApps() -> { sessions: [...] }
    bus.router().register_handler(
        "org.pyxis.appHost",
        "ListRunningApps",
        handler(move |msg| {
            Box::pin(async move {
                match services::AppHost::global().list_running_json() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // GetAppState(sessionId) -> { sessionId, state }
    bus.router().register_handler(
        "org.pyxis.appHost",
        "GetAppState",
        handler(move |msg| {
            Box::pin(async move {
                let sid = msg
                    .body
                    .get("sessionId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::AppHost::global().get_state_json(sid) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // BindSurface(appId, surfaceId, sessionId?, pid?) -> AppSession
    //
    // Called from the compositor (evo) when an XDG toplevel is mapped. It
    // attaches the Wayland window id to the matching AppSession (or
    // synthesises one for foreign-process windows) and emits an
    // `AppSurfaceMapped` signal so the shell can wire its UI slot.
    bus.router().register_handler(
        "org.pyxis.appHost",
        "BindSurface",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                let surface_id = msg
                    .body
                    .get("surfaceId")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32)
                    .unwrap_or(0);
                let session_id = msg.body.get("sessionId").and_then(|v| v.as_str());
                let pid = msg.body.get("pid").and_then(|v| v.as_u64()).map(|v| v as u32);
                match services::AppHost::global()
                    .bind_surface_json(app_id, surface_id, session_id, pid)
                {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // UnbindSurface(surfaceId) -> AppSession | { surfaceId, unbound: false }
    bus.router().register_handler(
        "org.pyxis.appHost",
        "UnbindSurface",
        handler(move |msg| {
            Box::pin(async move {
                let surface_id = msg
                    .body
                    .get("surfaceId")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32)
                    .unwrap_or(0);
                match services::AppHost::global().unbind_surface_json(surface_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // ListSurfaceSessions() -> { sessions: [...] }
    //
    // Returns only sessions that currently own at least one mapped
    // compositor surface. Useful for the dock to render "phantom" icons
    // for orphan surfaces.
    bus.router().register_handler(
        "org.pyxis.appHost",
        "ListSurfaceSessions",
        handler(move |msg| {
            Box::pin(async move {
                match services::AppHost::global().list_surface_sessions_json() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // SubscribeAppLifecycle() -> { interface }
    //
    // Echo's signal subscription is handled at the transport layer (see the
    // signal bus + connection broadcasting); this method exists so shells can
    // explicitly express intent and discover the canonical interface name.
    bus.router().register_handler(
        "org.pyxis.appHost",
        "SubscribeAppLifecycle",
        handler(move |msg| {
            Box::pin(async move {
                let result = json!({
                    "success": true,
                    "interface": services::APPHOST_IFACE,
                    "signals": [
                        "AppStarting",
                        "AppRunning",
                        "AppStopped",
                        "AppCrashed",
                        "AppSurfaceMapped",
                        "AppSurfaceUnmapped",
                    ],
                });
                Ok(Message::method_return(msg.header.message_id, result))
            })
        })
        .into(),
    );

    info!("✓ AppHost service handlers registered");
    Ok(())
}

// ==================== NOVA SERVICE HANDLERS ====================
async fn register_nova_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering Nova service handlers");

    services::Nova::global().set_bus(bus.clone());
    // Initial registry scan — discovers whatever manifest.webapp entries
    // are staged under the system/user app roots at daemon start. Safe to
    // fail (e.g. roots don't exist yet on a fresh image); logged, not fatal.
    if let Err(e) = services::Nova::global().reload() {
        tracing::warn!("nova: initial registry scan failed: {}", e);
    }

    // Launch(appId, params?, windowId?) -> { sessionId, appId, raised, windowId? }
    bus.router().register_handler(
        "org.pyxis.nova",
        "Launch",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                let params = msg.body.get("params").cloned();
                let window_id = msg
                    .body
                    .get("windowId")
                    .or_else(|| msg.body.get("window_id"))
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok());
                match services::Nova::global()
                    .launch_with_window(app_id, params, window_id)
                    .await
                {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Close(appId) -> { appId, sessionId }
    bus.router().register_handler(
        "org.pyxis.nova",
        "Close",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                match services::Nova::global().close(app_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Focus(appId, windowId?) -> { appId, sessionId, windowId } — restore + raise +
    // focus an already-running app's real compositor window.
    bus.router().register_handler(
        "org.pyxis.nova",
        "Focus",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                let window_id = msg
                    .body
                    .get("windowId")
                    .or_else(|| msg.body.get("window_id"))
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok());
                match services::Nova::global().focus_window(app_id, window_id).await {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // OpenExternalBrowser(url) -> { sessionId, appId, url } — real vela
    // window for an arbitrary external URL, bypassing Bloom's iframe-based
    // BrowserApp (which real sites' X-Frame-Options/CSP block). See
    // Nova::open_external_browser's doc comment for the full rationale.
    bus.router().register_handler(
        "org.pyxis.nova",
        "OpenExternalBrowser",
        handler(move |msg| {
            Box::pin(async move {
                let url = msg.body.get("url").and_then(|v| v.as_str()).unwrap_or("");
                match services::Nova::global().open_external_browser(url) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // TakeBrowserUrls() -> { urls } — links waiting for the running browser.
    bus.router().register_handler(
        "org.pyxis.nova",
        "TakeBrowserUrls",
        handler(move |msg| {
            Box::pin(async move {
                let urls = services::Nova::global().take_browser_urls();
                Ok(Message::method_return(msg.header.message_id, json!({ "urls": urls })))
            })
        })
        .into(),
    );

    // List() -> { apps: [...] }
    bus.router().register_handler(
        "org.pyxis.nova",
        "List",
        handler(move |msg| {
            Box::pin(async move {
                match services::Nova::global().list() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // GetInfo(appId) -> manifest projection
    bus.router().register_handler(
        "org.pyxis.nova",
        "GetInfo",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg.body.get("appId").and_then(|v| v.as_str()).unwrap_or("");
                match services::Nova::global().get_info(app_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // GetAppIcon(id | appId) -> { id, dataUrl, mimeType }
    bus.router().register_handler(
        "org.pyxis.nova",
        "GetAppIcon",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg
                    .body
                    .get("id")
                    .or_else(|| msg.body.get("appId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::Nova::global().get_app_icon(app_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // GetPermissions(appId?) -> { id, declared, revoked, effective } | { apps: [...] }
    bus.router().register_handler(
        "org.pyxis.nova",
        "GetPermissions",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg
                    .body
                    .get("appId")
                    .or_else(|| msg.body.get("id"))
                    .and_then(|v| v.as_str());
                match services::Nova::global().get_permissions(app_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // SetPermission(appId, permission, granted) -> { id, declared, revoked, effective }
    bus.router().register_handler(
        "org.pyxis.nova",
        "SetPermission",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg
                    .body
                    .get("appId")
                    .or_else(|| msg.body.get("id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let permission = msg
                    .body
                    .get("permission")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let Some(granted) = msg.body.get("granted").and_then(|v| v.as_bool()) else {
                    return Ok(Message::error(
                        msg.header.message_id,
                        "Missing 'granted' boolean parameter",
                    ));
                };
                match services::Nova::global().set_permission(app_id, permission, granted) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Install(packagePath) -> { appId, version }
    bus.router().register_handler(
        "org.pyxis.nova",
        "Install",
        handler(move |msg| {
            Box::pin(async move {
                let package_path = msg
                    .body
                    .get("packagePath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::Nova::global().install(package_path) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Uninstall(appId) -> { appId, removed }. The app's data and profile
    // always go with it (`purgeData`, which chose that, is gone).
    bus.router().register_handler(
        "org.pyxis.nova",
        "Uninstall",
        handler(move |msg| {
            Box::pin(async move {
                let app_id = msg
                    .body
                    .get("appId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                // It waits for a running app to exit before the profile
                // goes, so it runs off the runtime's threads.
                let uninstalled =
                    tokio::task::spawn_blocking(move || services::Nova::global().uninstall(&app_id))
                        .await
                        .unwrap_or_else(|e| Err(anyhow::anyhow!("uninstall failed: {e}")));
                match uninstalled {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Reload() -> { count }
    bus.router().register_handler(
        "org.pyxis.nova",
        "Reload",
        handler(move |msg| {
            Box::pin(async move {
                match services::Nova::global().reload() {
                    Ok(count) => Ok(Message::method_return(
                        msg.header.message_id,
                        json!({ "count": count }),
                    )),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Nova service handlers registered");
    Ok(())
}

// ==================== INSTALLER SERVICE HANDLERS ====================
// `.ipk`/opkg package installation. Owns the package layer only — every
// mutation ends by refreshing Nova's registry so the launcher stays in
// sync (see services/installer.rs's module doc for that split).
async fn register_installer_handlers(
    bus: &Arc<IPCBus>,
) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering Installer service handlers");

    services::InstallerService::global().set_bus(bus.clone());

    // ListAvailable(dir?) -> { packages: [...], count }
    bus.router().register_handler(
        "org.pyxis.installer",
        "ListAvailable",
        handler(move |msg| {
            Box::pin(async move {
                let dir = msg.body.get("dir").and_then(|v| v.as_str());
                match services::InstallerService::global().list_available(dir) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Inspect(packagePath) -> package metadata (no install)
    bus.router().register_handler(
        "org.pyxis.installer",
        "Inspect",
        handler(move |msg| {
            Box::pin(async move {
                let path = msg
                    .body
                    .get("packagePath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::InstallerService::global().inspect(path) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Install(packagePath, force?) -> { package, version, launchable, ... }
    bus.router().register_handler(
        "org.pyxis.installer",
        "Install",
        handler(move |msg| {
            Box::pin(async move {
                let path = msg
                    .body
                    .get("packagePath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let force = msg
                    .body
                    .get("force")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                match services::InstallerService::global()
                    .install(&path, force)
                    .await
                {
                    Ok(result) => {
                        if let Err(e) = services::sound::SoundService::system().play("success").await {
                            debug!("no install completion sound: {e}");
                        }
                        Ok(Message::method_return(msg.header.message_id, result))
                    }
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Remove(package, purge?) -> { package, registeredApps }
    bus.router().register_handler(
        "org.pyxis.installer",
        "Remove",
        handler(move |msg| {
            Box::pin(async move {
                let package = msg
                    .body
                    .get("package")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let purge = msg
                    .body
                    .get("purge")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                match services::InstallerService::global()
                    .remove(&package, purge)
                    .await
                {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // ListInstalled() -> { packages: [...], count }
    bus.router().register_handler(
        "org.pyxis.installer",
        "ListInstalled",
        handler(move |msg| {
            Box::pin(async move {
                match services::InstallerService::global().list_installed() {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Installer service handlers registered");
    Ok(())
}

// ==================== TERMINAL SERVICE HANDLERS ====================
async fn register_terminal_handlers(bus: &Arc<IPCBus>) -> Result<(), Box<dyn std::error::Error>> {
    info!("Registering Terminal service handlers");

    services::TerminalService::global().set_bus(bus.clone());

    // Open(cols?, rows?, cwd?) -> { terminalId }
    bus.router().register_handler(
        "org.pyxis.terminal",
        "Open",
        handler(move |msg| {
            Box::pin(async move {
                let cols = msg.body.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
                let rows = msg.body.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
                let cwd = msg.body.get("cwd").and_then(|v| v.as_str());
                match services::TerminalService::global().open_json(cols, rows, cwd) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Write(terminalId, data) -> { success }
    bus.router().register_handler(
        "org.pyxis.terminal",
        "Write",
        handler(move |msg| {
            Box::pin(async move {
                let terminal_id = msg
                    .body
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let data = msg.body.get("data").and_then(|v| v.as_str()).unwrap_or("");
                match services::TerminalService::global().write_json(terminal_id, data) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Resize(terminalId, cols, rows) -> { success }
    bus.router().register_handler(
        "org.pyxis.terminal",
        "Resize",
        handler(move |msg| {
            Box::pin(async move {
                let terminal_id = msg
                    .body
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let cols = msg.body.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
                let rows = msg.body.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
                match services::TerminalService::global().resize_json(terminal_id, cols, rows) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    // Close(terminalId) -> { success }
    bus.router().register_handler(
        "org.pyxis.terminal",
        "Close",
        handler(move |msg| {
            Box::pin(async move {
                let terminal_id = msg
                    .body
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match services::TerminalService::global().close_json(terminal_id) {
                    Ok(result) => Ok(Message::method_return(msg.header.message_id, result)),
                    Err(e) => Ok(Message::error(msg.header.message_id, &format!("{e:#}"))),
                }
            })
        })
        .into(),
    );

    info!("✓ Terminal service handlers registered");
    Ok(())
}

fn print_startup_info() {
    println!();
    println!("╔════════════════════════════════════════╗");
    println!("║ Echo IPC Bus - Running                 ║");
    println!("╠════════════════════════════════════════╣");
    println!("║ Socket: $XDG_RUNTIME_DIR/pyxis/        ║");
    println!("║         echo.sock                      ║");
    println!("╠════════════════════════════════════════╣");
    println!("║ Status: READY                          ║");
    println!("╚════════════════════════════════════════╝");
    println!();
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    use pyxis_echo::security::Tier;

    /// A bus with one method, `wait`, that answers `{was}` after `ms`. `quick` is
    /// the same under another name.
    async fn test_bus(dir: &std::path::Path) -> Arc<IPCBus> {
        let bus = Arc::new(IPCBus::new(dir.join("echo.sock")).await.unwrap());
        for method in ["wait", "quick"] {
            bus.router().register_handler(
                "test.svc",
                method,
                handler(|msg| {
                    Box::pin(async move {
                        let ms = msg.body["ms"].as_u64().unwrap_or(0);
                        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                        Ok(Message::method_return(msg.header.message_id, json!({ "was": msg.body["name"] })))
                    })
                })
                .into(),
            );
        }
        bus.start().await.unwrap();
        start_connection_handler(bus.clone());
        bus
    }

    async fn call(client: &mut UnixStream, method: &str, name: &str, ms: u64) {
        let call = Message::method_call("test.svc", "test.svc", method, json!({ "name": name, "ms": ms })).unwrap();
        UnixSocketTransport::send_message(client, &serde_json::to_vec(&call).unwrap()).await.unwrap();
    }

    async fn heard(client: &mut UnixStream) -> Message {
        serde_json::from_slice(&UnixSocketTransport::recv_message(client).await.unwrap()).unwrap()
    }

    /// Settings scans for Wi-Fi networks while the network drops: it must hear so
    /// at once, and a quick call must not wait for the scan. A second call of the
    /// same method does wait.
    #[tokio::test]
    async fn a_slow_call_holds_nobody_up() {
        let dir = tempfile::tempdir().unwrap();
        let bus = test_bus(dir.path()).await;
        let mut client = UnixStream::connect(dir.path().join("echo.sock")).await.unwrap();
        let started = std::time::Instant::now();
        call(&mut client, "wait", "slow", 1500).await;
        call(&mut client, "wait", "after slow", 0).await;
        call(&mut client, "quick", "quick", 0).await;
        assert_eq!(heard(&mut client).await.body["was"], "quick");
        bus.emit_signal("org.pyxis.network", "StatusChanged", json!({})).await.unwrap();
        assert_eq!(heard(&mut client).await.header.method, "StatusChanged");
        assert!(started.elapsed().as_millis() < 1000, "{:?}", started.elapsed());
        assert_eq!(heard(&mut client).await.body["was"], "slow");
        assert_eq!(heard(&mut client).await.body["was"], "after slow");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn queued_signals_arrive_in_order_past_a_client_that_stopped_reading() {
        let dir = tempfile::tempdir().unwrap();
        let bus = test_bus(dir.path()).await;
        let mut stuck = UnixStream::connect(dir.path().join("echo.sock")).await.unwrap();
        let mut client = UnixStream::connect(dir.path().join("echo.sock")).await.unwrap();
        for one in [&mut stuck, &mut client] {
            call(one, "quick", "here", 0).await;
            heard(one).await;
        }
        let from = bus.clone();
        let text = "x".repeat(2000);
        std::thread::spawn(move || {
            for n in 0..2000 {
                from.queue_signal("org.pyxis.terminal", "TerminalOutput", json!({ "n": n, "data": text }));
            }
        });
        for n in 0..2000 {
            let signal = tokio::time::timeout(std::time::Duration::from_secs(8), heard(&mut client)).await;
            assert_eq!(signal.expect("nothing for 8 s").body["n"], n);
        }
        assert_eq!(bus.connection_count(), 1, "the one that stopped reading is gone");
    }

    #[test]
    fn root_never_holds() {
        let b = json!({"path": "/tmp/x.ipk"});
        assert_eq!(hold_decision(Tier::Root, None, "org.pyxis.installer", "Install", &b, false), Hold::None);
    }

    #[test]
    fn shell_holds_as_bloom_and_app_as_its_id() {
        let b = json!({"path": "/tmp/x.ipk"});
        match hold_decision(Tier::Shell, None, "org.pyxis.installer", "Install", &b, false) {
            Hold::Ask(id, req) => {
                assert_eq!(id, "org.pyxis.bloom");
                assert_eq!(req.action, "package.install");
            }
            other => panic!("{other:?}"),
        }
        match hold_decision(Tier::App, Some("org.pyxis.settings"), "org.pyxis.installer", "Install", &b, false) {
            Hold::Ask(id, _) => assert_eq!(id, "org.pyxis.settings"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_live_system_joins_a_network_without_asking() {
        let b = json!({"ssid": "Home", "password": "p"});
        let net = |tier, app, live| hold_decision(tier, app, "org.pyxis.network", "connectWifi", &b, live);
        let settings = Some("org.pyxis.settings");
        assert_eq!(net(Tier::App, settings, true), Hold::None);
        assert_eq!(net(Tier::Shell, None, true), Hold::None);
        assert!(matches!(net(Tier::App, settings, false), Hold::Ask(..)));
        // An app Echo can't name is still refused, and nothing else is let through.
        assert_eq!(net(Tier::App, None, true), Hold::Refuse);
        let pkg = json!({"path": "/home/x/a.ipk"});
        assert!(matches!(
            hold_decision(Tier::App, settings, "org.pyxis.installer", "Install", &pkg, true),
            Hold::Ask(..)
        ));
    }

    #[test]
    fn unresolved_app_is_refused_and_plain_calls_pass() {
        let b = json!({"path": "/tmp/x.ipk"});
        assert_eq!(hold_decision(Tier::App, None, "org.pyxis.installer", "Install", &b, false), Hold::Refuse);
        assert_eq!(hold_decision(Tier::Shell, None, "org.pyxis.audio", "setVolume", &json!({}), false), Hold::None);
    }
}
