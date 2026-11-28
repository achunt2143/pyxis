pub mod echo_ipc;
pub mod lifecycle;
pub mod process;
pub mod resources;
pub mod signals;
pub mod systemd;
pub mod tree;

pub use echo_ipc::ShiftEchoService;
pub use lifecycle::{LifecycleEvent, ProcessLifecycle};
pub use process::{Process, ProcessInfo, ProcessState};
pub use resources::{sample_system_resources, ResourceLimit, ResourceManager, ResourceUsage};
pub use signals::SignalHandler;
pub use systemd::{MockUnitManager, SystemdUnitManager, TransientUnitSpec, UnitManager, UnitStatus};
pub use tree::{ProcessNode, ProcessTree};

use anyhow::Result;
use dashmap::DashMap;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;

/// Shift: policy and bookkeeping layer over systemd for Pyxis.
pub struct Shift {
    echo_service: Arc<ShiftEchoService>,
}

impl Shift {
    /// Initialize Shift backed by [`SystemdUnitManager`] (or `MockUnitManager` in unit tests).
    pub async fn new() -> Result<Self> {
        #[cfg(test)]
        let unit_manager: Arc<dyn UnitManager> = Arc::new(MockUnitManager::new());
        #[cfg(not(test))]
        let unit_manager: Arc<dyn UnitManager> = Arc::new(SystemdUnitManager);

        Self::with_unit_manager(unit_manager).await
    }

    /// Initialize Shift with a specific [`UnitManager`] backend.
    pub async fn with_unit_manager(unit_manager: Arc<dyn UnitManager>) -> Result<Self> {
        tracing::info!("Initializing Shift Process Manager");
        let processes = Arc::new(DashMap::new());
        let process_tree = Arc::new(RwLock::new(ProcessTree::new()));
        let resource_manager = Arc::new(ResourceManager::new()?);
        let signal_handler = Arc::new(SignalHandler::new()?);
        let lifecycle = Arc::new(ProcessLifecycle::new());
        let next_pid = Arc::new(parking_lot::Mutex::new(1000));

        let echo_service = Arc::new(ShiftEchoService::with_state(
            processes,
            process_tree,
            resource_manager,
            signal_handler,
            lifecycle,
            unit_manager,
            next_pid,
        )?);

        Ok(Shift { echo_service })
    }

    /// Register with Echo IPC bus and run the background duplex broker.
    pub async fn register_echo(&self) -> Result<()> {
        let _handle = self.echo_service.start_broker().await?;
        Ok(())
    }

    /// Launch a process as a transient systemd unit.
    pub async fn launch(&self, config: ProcessLaunchConfig) -> Result<u32> {
        let info = self.echo_service.launch_with_config(config).await?;
        Ok(info.pid)
    }

    /// Terminate a process via its transient systemd unit.
    pub async fn terminate(&self, pid: u32, signal: i32) -> Result<()> {
        let _ = self.echo_service.terminate_with_signal(pid, signal).await?;
        Ok(())
    }

    /// Kill a process forcefully (SIGKILL).
    pub async fn kill(&self, pid: u32) -> Result<()> {
        self.terminate(pid, libc::SIGKILL).await
    }

    /// Suspend a process (SIGSTOP).
    pub async fn suspend(&self, pid: u32) -> Result<()> {
        self.echo_service.handle_suspend_process(pid).await
    }

    /// Resume a process (SIGCONT).
    pub async fn resume(&self, pid: u32) -> Result<()> {
        self.echo_service.handle_resume_process(pid).await
    }

    pub fn get_process_info(&self, pid: u32) -> Option<ProcessInfo> {
        self.echo_service
            .processes
            .get(&pid)
            .map(|p| p.get_info())
    }

    pub fn list_processes(&self) -> Vec<ProcessInfo> {
        let mut out: Vec<ProcessInfo> = self
            .echo_service
            .processes
            .iter()
            .map(|entry| entry.value().get_info())
            .collect();
        out.sort_by_key(|p| p.pid);
        out
    }

    pub fn get_process_tree(&self) -> Vec<ProcessNode> {
        self.echo_service.process_tree.read().get_tree_structure()
    }

    pub fn get_resource_usage(&self, pid: u32) -> Result<ResourceUsage> {
        self.echo_service.resource_manager.get_usage(pid)
    }

    pub async fn set_resource_limits(&self, pid: u32, limits: ResourceLimit) -> Result<()> {
        let val = serde_json::to_value(limits)?;
        self.echo_service.handle_set_resource_limits(pid, val).await
    }

    pub async fn update_resource_usage(&self) -> Result<()> {
        self.echo_service.sample_all_resources().await
    }

    pub async fn reconcile_units(&self) -> Result<()> {
        self.echo_service.reconcile_units().await
    }

    pub fn get_children(&self, pid: u32) -> Vec<u32> {
        self.echo_service.process_tree.read().get_children(pid)
    }

    pub fn get_parent(&self, pid: u32) -> Option<u32> {
        self.echo_service.process_tree.read().get_parent(pid)
    }

    pub fn get_ancestors(&self, pid: u32) -> Vec<u32> {
        self.echo_service.process_tree.read().get_ancestors(pid)
    }

    pub fn get_descendants(&self, pid: u32) -> Vec<u32> {
        self.echo_service.process_tree.read().get_descendants(pid)
    }

    pub fn get_all_resource_usage(&self) -> Vec<ResourceUsage> {
        self.echo_service.resource_manager.all_processes_usage()
    }

    pub fn get_lifecycle_events(&self, pid: u32) -> Vec<lifecycle::LifecycleEventRecord> {
        self.echo_service.lifecycle.get_events(pid)
    }

    pub async fn handle_signals(&self) -> Result<()> {
        self.echo_service.signal_handler.listen().await
    }

    pub async fn shutdown_all(&self) -> Result<()> {
        tracing::info!("Shutting down all Shift-managed units");
        let pids: Vec<u32> = self
            .echo_service
            .processes
            .iter()
            .map(|e| *e.key())
            .collect();
        for pid in pids {
            if let Err(e) = self.terminate(pid, libc::SIGTERM).await {
                tracing::warn!("Failed to terminate process {}: {}", pid, e);
            }
        }
        Ok(())
    }

    pub fn echo_service(&self) -> &ShiftEchoService {
        &self.echo_service
    }
}

/// Configuration for launching a process.
#[derive(Debug, Clone)]
pub struct ProcessLaunchConfig {
    pub app_id: String,
    pub executable: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub working_dir: String,
    pub parent_pid: Option<u32>,
    pub memory_limit_mb: u32,
    pub cpu_shares: u32,
    pub io_priority: u8,
    pub nice: i32,
}

impl Default for ProcessLaunchConfig {
    fn default() -> Self {
        ProcessLaunchConfig {
            app_id: String::new(),
            executable: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
            working_dir: "/".to_string(),
            parent_pid: None,
            memory_limit_mb: 256,
            cpu_shares: 1024,
            io_priority: 4,
            nice: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_shift_initialization() {
        let shift = Shift::new().await.unwrap();
        assert!(shift.list_processes().is_empty());
    }

    #[tokio::test]
    async fn test_launch_and_terminate() {
        let shift = Shift::new().await.unwrap();
        let pid = shift
            .launch(ProcessLaunchConfig {
                app_id: "org.pyxis.notes".to_string(),
                executable: "/bin/true".to_string(),
                ..Default::default()
            })
            .await
            .unwrap();
        let info = shift.get_process_info(pid).unwrap();
        assert!(info.os_pid.is_some());
        assert!(info.unit_name.as_deref().unwrap().ends_with(".service"));

        shift.terminate(pid, libc::SIGTERM).await.unwrap();
        assert!(shift.get_process_info(pid).is_none());
    }

    #[tokio::test]
    async fn test_never_signals_an_internal_id_as_a_kernel_pid() {
        let proc_no_os = Process::new(
            1000,
            None,
            None,
            ProcessLaunchConfig {
                app_id: "test.app".to_string(),
                executable: "/bin/true".to_string(),
                ..Default::default()
            },
        )
        .unwrap();

        let err = proc_no_os
            .send_signal(libc::SIGSTOP)
            .expect_err("there is no OS process to stop");
        assert!(
            err.to_string().contains("no OS process"),
            "must refuse for the right reason, not fail inside kill(2): {err}"
        );
    }
}
