use anyhow::Result;
use chrono::{DateTime, Utc};
use libc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Represents a process tracked by Shift (backed by a systemd transient unit).
pub struct Process {
    /// Shift's own bookkeeping id (starts at 1000). Never pass to kill(2) directly.
    pub pid: u32,
    /// Real kernel PID (systemd unit `MainPID`), when live.
    pub os_pid: Mutex<Option<u32>>,
    /// Backing systemd transient unit name (e.g. `pyxis-proc-app-1000.service`).
    pub unit_name: Option<String>,
    pub app_id: String,
    pub executable: String,
    pub state: Mutex<ProcessState>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessState {
    Created,
    Running,
    Suspended,
    Zombie,
    Exited,
}

impl Process {
    pub fn new(
        pid: u32,
        os_pid: Option<u32>,
        unit_name: Option<String>,
        config: crate::ProcessLaunchConfig,
    ) -> Result<Self> {
        Ok(Process {
            pid,
            os_pid: Mutex::new(os_pid),
            unit_name,
            app_id: config.app_id,
            executable: config.executable,
            state: Mutex::new(ProcessState::Created),
            created_at: Utc::now(),
        })
    }

    pub fn kernel_pid(&self) -> Option<u32> {
        *self.os_pid.lock()
    }

    pub fn set_kernel_pid(&self, os_pid: Option<u32>) {
        *self.os_pid.lock() = os_pid;
    }

    pub fn get_info(&self) -> ProcessInfo {
        ProcessInfo {
            pid: self.pid,
            os_pid: self.kernel_pid(),
            unit_name: self.unit_name.clone(),
            app_id: self.app_id.clone(),
            executable: self.executable.clone(),
            state: *self.state.lock(),
            created_at: self.created_at.to_rfc3339(),
            uptime_seconds: self.get_uptime(),
        }
    }

    /// Signal the OS process behind this entry, refusing if there is none.
    pub fn send_signal(&self, signal: i32) -> Result<()> {
        let Some(os_pid) = self.kernel_pid() else {
            anyhow::bail!(
                "process {} ({}) has no OS process to signal",
                self.pid,
                self.app_id
            );
        };
        unsafe {
            if libc::kill(os_pid as libc::pid_t, signal) == 0 {
                Ok(())
            } else {
                Err(anyhow::anyhow!(
                    "Failed to send signal {} to process {} (os pid {}): {}",
                    signal,
                    self.pid,
                    os_pid,
                    std::io::Error::last_os_error()
                ))
            }
        }
    }

    pub fn update_state(&self, new_state: ProcessState) {
        *self.state.lock() = new_state;
    }

    pub fn get_state(&self) -> ProcessState {
        *self.state.lock()
    }

    pub fn get_uptime(&self) -> u64 {
        let now = Utc::now();
        let duration = now.signed_duration_since(self.created_at);
        duration.num_seconds().max(0) as u64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub os_pid: Option<u32>,
    pub unit_name: Option<String>,
    pub app_id: String,
    pub executable: String,
    pub state: ProcessState,
    pub created_at: String,
    pub uptime_seconds: u64,
}

impl ProcessInfo {
    pub fn state_string(&self) -> String {
        match self.state {
            ProcessState::Created => "Created".to_string(),
            ProcessState::Running => "Running".to_string(),
            ProcessState::Suspended => "Suspended".to_string(),
            ProcessState::Zombie => "Zombie".to_string(),
            ProcessState::Exited => "Exited".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_creation() {
        let config = crate::ProcessLaunchConfig {
            app_id: "test-app".to_string(),
            executable: "/usr/bin/test".to_string(),
            ..Default::default()
        };
        let process = Process::new(1001, None, None, config).unwrap();
        assert_eq!(process.pid, 1001);
        assert_eq!(process.app_id, "test-app");
        assert_eq!(process.get_state(), ProcessState::Created);
    }

    #[test]
    fn test_process_state_transition() {
        let config = crate::ProcessLaunchConfig {
            app_id: "test-app".to_string(),
            executable: "/usr/bin/test".to_string(),
            ..Default::default()
        };
        let process = Process::new(1001, None, None, config).unwrap();
        process.update_state(ProcessState::Running);
        assert_eq!(process.get_state(), ProcessState::Running);
        process.update_state(ProcessState::Suspended);
        assert_eq!(process.get_state(), ProcessState::Suspended);
    }
}
