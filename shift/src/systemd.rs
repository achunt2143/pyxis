//! systemd transient unit backend for Shift.
//!
//! Shift is the policy and bookkeeping layer over systemd rather than an
//! independent PID 1: every managed process runs as a transient `.service`
//! unit under `pyxis.slice` via `systemd-run`, queried and signalled through
//! `systemctl`.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use dashmap::DashMap;
use tokio::process::Command;

use crate::resources::ResourceLimit;

/// Specification for launching a transient systemd service unit.
#[derive(Debug, Clone)]
pub struct TransientUnitSpec {
    pub unit_name: String,
    pub slice: String,
    pub executable: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
    pub env: HashMap<String, String>,
    pub memory_limit_mb: Option<u32>,
    pub cpu_shares: Option<u32>,
    pub max_threads: Option<u32>,
    pub nice: Option<i32>,
}

/// Snapshot of a transient systemd unit queried via `systemctl show`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitStatus {
    pub unit_name: String,
    pub main_pid: Option<u32>,
    pub active_state: String,
    pub sub_state: String,
    pub memory_current_bytes: Option<u64>,
    pub cpu_usage_nsec: Option<u64>,
    pub exec_main_status: Option<i32>,
}

impl UnitStatus {
    pub fn is_live(&self) -> bool {
        matches!(self.active_state.as_str(), "active" | "activating" | "reloading")
    }

    pub fn has_failed(&self) -> bool {
        self.active_state == "failed"
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Backend abstraction over `systemd-run` / `systemctl` so unit tests can
/// exercise Shift's supervision logic without PID 1 systemd.
pub trait UnitManager: Send + Sync {
    fn start_transient(&self, spec: TransientUnitSpec) -> BoxFuture<'_, Result<UnitStatus>>;
    fn stop_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<()>>;
    fn kill_unit(&self, unit_name: &str, signal: i32) -> BoxFuture<'_, Result<()>>;
    fn query_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<Option<UnitStatus>>>;
    fn set_properties(&self, unit_name: &str, limits: &ResourceLimit) -> BoxFuture<'_, Result<()>>;
}

/// Real systemd transient-unit manager backed by `systemd-run` and `systemctl`.
#[derive(Debug, Default)]
pub struct SystemdUnitManager;

impl SystemdUnitManager {
    pub fn cpu_shares_to_weight(shares: u32) -> u32 {
        ((shares as u64 * 100) / 1024).clamp(1, 10_000) as u32
    }

    /// Build the CLI argument list passed to `systemd-run`.
    pub fn build_systemd_run_args(spec: &TransientUnitSpec) -> Vec<String> {
        let mut args = vec![
            format!("--unit={}", spec.unit_name),
            "--service-type=exec".to_string(),
            "--no-block".to_string(),
            format!("--property=Slice={}", spec.slice),
        ];

        if let Some(wd) = spec.working_dir.as_deref().filter(|s| !s.is_empty()) {
            args.push(format!("--working-directory={wd}"));
        }

        if let Some(mem_mb) = spec.memory_limit_mb.filter(|&m| m > 0) {
            let bytes = (mem_mb as u64) * 1024 * 1024;
            args.push(format!("--property=MemoryMax={bytes}"));
        }
        if let Some(shares) = spec.cpu_shares.filter(|&s| s > 0) {
            args.push(format!("--property=CPUWeight={}", Self::cpu_shares_to_weight(shares)));
        }
        if let Some(tasks) = spec.max_threads.filter(|&t| t > 0) {
            args.push(format!("--property=TasksMax={tasks}"));
        }
        if let Some(nice) = spec.nice.filter(|&n| n != 0) {
            args.push(format!("--property=Nice={nice}"));
        }

        let mut env_keys: Vec<&String> = spec.env.keys().collect();
        env_keys.sort();
        for key in env_keys {
            if let Some(val) = spec.env.get(key) {
                args.push("--setenv".to_string());
                args.push(format!("{key}={val}"));
            }
        }

        args.push("--".to_string());
        args.push(spec.executable.clone());
        args.extend(spec.args.iter().cloned());
        args
    }

    /// Parse `systemctl show --property=...` output.
    pub fn parse_show_output(unit_name: &str, stdout: &str) -> Option<UnitStatus> {
        let mut map: HashMap<&str, &str> = HashMap::new();
        for line in stdout.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim(), v.trim());
            }
        }
        if map.get("LoadState").copied() == Some("not-found") {
            return None;
        }
        let main_pid = map
            .get("MainPID")
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&p| p > 0);
        let active_state = map
            .get("ActiveState")
            .copied()
            .unwrap_or("unknown")
            .to_string();
        let sub_state = map
            .get("SubState")
            .copied()
            .unwrap_or("unknown")
            .to_string();
        let parse_u64 = |key: &str| {
            map.get(key)
                .filter(|s| **s != "[not set]" && **s != "infinity")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v != u64::MAX)
        };
        let memory_current_bytes = parse_u64("MemoryCurrent");
        let cpu_usage_nsec = parse_u64("CPUUsageNSec");
        let exec_main_status = map
            .get("ExecMainStatus")
            .and_then(|s| s.parse::<i32>().ok());

        Some(UnitStatus {
            unit_name: unit_name.to_string(),
            main_pid,
            active_state,
            sub_state,
            memory_current_bytes,
            cpu_usage_nsec,
            exec_main_status,
        })
    }

    async fn show_raw(unit_name: &str) -> Result<Option<UnitStatus>> {
        let output = Command::new("systemctl")
            .args([
                "show",
                "--property=LoadState,MainPID,ActiveState,SubState,MemoryCurrent,CPUUsageNSec,ExecMainStatus",
                unit_name,
            ])
            .output()
            .await
            .context("invoke systemctl show")?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!("systemctl show {} failed: {}", unit_name, stderr.trim()));
        }
        Ok(Self::parse_show_output(
            unit_name,
            &String::from_utf8_lossy(&output.stdout),
        ))
    }
}

impl UnitManager for SystemdUnitManager {
    fn start_transient(&self, spec: TransientUnitSpec) -> BoxFuture<'_, Result<UnitStatus>> {
        Box::pin(async move {
            let args = Self::build_systemd_run_args(&spec);
            let output = Command::new("systemd-run")
                .args(&args)
                .output()
                .await
                .context("invoke systemd-run")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(anyhow!(
                    "systemd-run for {} failed: {}",
                    spec.unit_name,
                    stderr.trim()
                ));
            }
            // Wait briefly for --no-block exec unit to settle MainPID.
            let mut last = None;
            for _ in 0..20 {
                if let Some(status) = Self::show_raw(&spec.unit_name).await? {
                    if status.main_pid.is_some() || !status.is_live() {
                        return Ok(status);
                    }
                    last = Some(status);
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            Ok(last.unwrap_or(UnitStatus {
                unit_name: spec.unit_name,
                main_pid: None,
                active_state: "activating".to_string(),
                sub_state: "start".to_string(),
                memory_current_bytes: None,
                cpu_usage_nsec: None,
                exec_main_status: None,
            }))
        })
    }

    fn stop_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<()>> {
        let unit = unit_name.to_string();
        Box::pin(async move {
            let output = Command::new("systemctl")
                .args(["stop", &unit])
                .output()
                .await
                .context("invoke systemctl stop")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(anyhow!("systemctl stop {} failed: {}", unit, stderr.trim()));
            }
            let _ = Command::new("systemctl")
                .args(["reset-failed", &unit])
                .output()
                .await;
            Ok(())
        })
    }

    fn kill_unit(&self, unit_name: &str, signal: i32) -> BoxFuture<'_, Result<()>> {
        let unit = unit_name.to_string();
        Box::pin(async move {
            let sig = format!("{signal}");
            let output = Command::new("systemctl")
                .args(["kill", "--kill-whom=all", "--signal", &sig, &unit])
                .output()
                .await
                .context("invoke systemctl kill")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(anyhow!("systemctl kill {} failed: {}", unit, stderr.trim()));
            }
            Ok(())
        })
    }

    fn query_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<Option<UnitStatus>>> {
        let unit = unit_name.to_string();
        Box::pin(async move { Self::show_raw(&unit).await })
    }

    fn set_properties(&self, unit_name: &str, limits: &ResourceLimit) -> BoxFuture<'_, Result<()>> {
        let unit = unit_name.to_string();
        let mem_bytes = (limits.memory_limit_mb as u64) * 1024 * 1024;
        let cpu_weight = Self::cpu_shares_to_weight(limits.cpu_shares);
        let max_threads = limits.max_threads;
        Box::pin(async move {
            let mut props = vec![
                "set-property".to_string(),
                unit.clone(),
                format!("CPUWeight={cpu_weight}"),
            ];
            if mem_bytes > 0 {
                props.push(format!("MemoryMax={mem_bytes}"));
            }
            if max_threads > 0 {
                props.push(format!("TasksMax={max_threads}"));
            }
            let output = Command::new("systemctl")
                .args(&props)
                .output()
                .await
                .context("invoke systemctl set-property")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(anyhow!(
                    "systemctl set-property {} failed: {}",
                    unit,
                    stderr.trim()
                ));
            }
            Ok(())
        })
    }
}

/// Deterministic in-memory `UnitManager` for tests (no root or systemd needed).
#[derive(Debug, Default)]
pub struct MockUnitManager {
    units: Arc<DashMap<String, UnitStatus>>,
    specs: Arc<DashMap<String, TransientUnitSpec>>,
    next_pid: AtomicU32,
}

impl MockUnitManager {
    pub fn new() -> Self {
        Self {
            units: Arc::new(DashMap::new()),
            specs: Arc::new(DashMap::new()),
            next_pid: AtomicU32::new(20_000),
        }
    }

    pub fn recorded_spec(&self, unit_name: &str) -> Option<TransientUnitSpec> {
        self.specs.get(unit_name).map(|s| s.clone())
    }

    pub fn simulate_exit(&self, unit_name: &str, code: i32) {
        if let Some(mut entry) = self.units.get_mut(unit_name) {
            entry.active_state = if code == 0 {
                "inactive".to_string()
            } else {
                "failed".to_string()
            };
            entry.sub_state = if code == 0 {
                "dead".to_string()
            } else {
                "failed".to_string()
            };
            entry.exec_main_status = Some(code);
        }
    }
}

impl UnitManager for MockUnitManager {
    fn start_transient(&self, spec: TransientUnitSpec) -> BoxFuture<'_, Result<UnitStatus>> {
        let pid = self.next_pid.fetch_add(1, Ordering::Relaxed);
        let status = UnitStatus {
            unit_name: spec.unit_name.clone(),
            main_pid: Some(pid),
            active_state: "active".to_string(),
            sub_state: "running".to_string(),
            memory_current_bytes: Some(12 * 1024 * 1024),
            cpu_usage_nsec: Some(50_000_000),
            exec_main_status: None,
        };
        self.specs.insert(spec.unit_name.clone(), spec);
        self.units.insert(status.unit_name.clone(), status.clone());
        Box::pin(async move { Ok(status) })
    }

    fn stop_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<()>> {
        if let Some(mut entry) = self.units.get_mut(unit_name) {
            entry.active_state = "inactive".to_string();
            entry.sub_state = "dead".to_string();
            entry.exec_main_status = Some(0);
        }
        Box::pin(async { Ok(()) })
    }

    fn kill_unit(&self, unit_name: &str, signal: i32) -> BoxFuture<'_, Result<()>> {
        if let Some(mut entry) = self.units.get_mut(unit_name) {
            if signal == libc::SIGTERM || signal == libc::SIGKILL {
                entry.active_state = "inactive".to_string();
                entry.sub_state = "dead".to_string();
                entry.exec_main_status = Some(128 + signal);
            }
        }
        Box::pin(async { Ok(()) })
    }

    fn query_unit(&self, unit_name: &str) -> BoxFuture<'_, Result<Option<UnitStatus>>> {
        let status = self.units.get(unit_name).map(|u| u.clone());
        Box::pin(async move { Ok(status) })
    }

    fn set_properties(&self, unit_name: &str, limits: &ResourceLimit) -> BoxFuture<'_, Result<()>> {
        if !self.units.contains_key(unit_name) {
            let missing = unit_name.to_string();
            return Box::pin(async move { Err(anyhow!("unit {missing} not found")) });
        }
        if let Some(mut spec) = self.specs.get_mut(unit_name) {
            spec.memory_limit_mb = Some(limits.memory_limit_mb);
            spec.cpu_shares = Some(limits.cpu_shares);
            spec.max_threads = Some(limits.max_threads);
        }
        Box::pin(async { Ok(()) })
    }
}

/// Sanitize a component for inclusion in a systemd unit name.
pub fn sanitize_unit_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "proc".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_transient_unit_args_with_resource_properties() {
        let mut env = HashMap::new();
        env.insert("FOO".to_string(), "bar".to_string());
        let spec = TransientUnitSpec {
            unit_name: "pyxis-proc-1.service".to_string(),
            slice: "pyxis.slice".to_string(),
            executable: "/usr/bin/env".to_string(),
            args: vec!["--flag".to_string()],
            working_dir: Some("/tmp".to_string()),
            env,
            memory_limit_mb: Some(512),
            cpu_shares: Some(1024),
            max_threads: Some(64),
            nice: Some(5),
        };
        let args = SystemdUnitManager::build_systemd_run_args(&spec);
        assert!(args.contains(&"--unit=pyxis-proc-1.service".to_string()));
        assert!(args.contains(&"--property=Slice=pyxis.slice".to_string()));
        assert!(args.contains(&"--property=MemoryMax=536870912".to_string()));
        assert!(args.contains(&"--property=CPUWeight=100".to_string()));
        assert!(args.contains(&"--property=TasksMax=64".to_string()));
        assert!(args.contains(&"--property=Nice=5".to_string()));
        assert!(args.contains(&"--working-directory=/tmp".to_string()));
        assert!(args.windows(2).any(|w| w == ["--setenv", "FOO=bar"]));
        let sep = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(&args[sep + 1..], ["/usr/bin/env", "--flag"]);
    }

    #[test]
    fn parses_systemctl_show_output() {
        let raw = "LoadState=loaded\nMainPID=4321\nActiveState=active\nSubState=running\nMemoryCurrent=10485760\nCPUUsageNSec=250000000\nExecMainStatus=0\n";
        let st = SystemdUnitManager::parse_show_output("pyxis-proc-1.service", raw).unwrap();
        assert_eq!(st.main_pid, Some(4321));
        assert_eq!(st.active_state, "active");
        assert_eq!(st.memory_current_bytes, Some(10_485_760));
        assert_eq!(st.cpu_usage_nsec, Some(250_000_000));
        assert!(st.is_live());

        let missing = "LoadState=not-found\nMainPID=0\nActiveState=inactive\n";
        assert!(SystemdUnitManager::parse_show_output("missing.service", missing).is_none());
    }
}
