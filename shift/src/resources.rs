use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use dashmap::DashMap;
use procfs::{KernelStats, Meminfo};
use serde::{Deserialize, Serialize};
use tracing;

/// Resource management for processes
pub struct ResourceManager {
    limits: Arc<DashMap<u32, ResourceLimit>>,
    usage: Arc<DashMap<u32, ResourceUsage>>,
    cpu_samples: Arc<DashMap<u32, CpuSample>>,
}

#[derive(Debug, Clone)]
pub struct CpuSample {
    pub total_ticks: u64,
    pub sampled_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLimit {
    pub memory_limit_mb: u32,
    pub cpu_shares: u32,
    pub io_priority: u8,
    pub max_fds: u32,
    pub max_threads: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceUsage {
    pub pid: u32,
    pub memory_mb: u32,
    pub cpu_percent: f32,
    pub cpu_time_ms: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub num_threads: u32,
    pub num_fds: u32,
}

impl Default for ResourceLimit {
    fn default() -> Self {
        ResourceLimit {
            memory_limit_mb: 256,
            cpu_shares: 1024,
            io_priority: 4,
            max_fds: 1024,
            max_threads: 64,
        }
    }
}

impl ResourceManager {
    pub fn new() -> Result<Self> {
        tracing::info!("Initializing Resource Manager");

        Ok(ResourceManager {
            limits: Arc::new(DashMap::new()),
            usage: Arc::new(DashMap::new()),
            cpu_samples: Arc::new(DashMap::new()),
        })
    }

    pub fn account_process(&self, pid: u32) -> Result<()> {
        self.limits.insert(pid, ResourceLimit::default());
        self.usage.insert(
            pid,
            ResourceUsage {
                pid,
                memory_mb: 0,
                cpu_percent: 0.0,
                cpu_time_ms: 0,
                io_read_bytes: 0,
                io_write_bytes: 0,
                num_threads: 1,
                num_fds: 3,
            },
        );

        tracing::debug!("Resource accounting started for process {}", pid);
        Ok(())
    }

    pub fn cleanup_process(&self, pid: u32) -> Result<()> {
        self.limits.remove(&pid);
        self.usage.remove(&pid);
        self.cpu_samples.remove(&pid);

        tracing::debug!("Resource cleanup for process {}", pid);
        Ok(())
    }

    pub fn set_limits(&self, pid: u32, limits: ResourceLimit) -> Result<()> {
        self.limits.insert(pid, limits.clone());

        tracing::info!(
            "Resource limits recorded for process {}: memory_mb={}, cpu_shares={}",
            pid,
            limits.memory_limit_mb,
            limits.cpu_shares
        );
        Ok(())
    }

    pub fn get_limits(&self, pid: u32) -> Option<ResourceLimit> {
        self.limits.get(&pid).map(|entry| entry.clone())
    }

    pub fn get_usage(&self, pid: u32) -> Result<ResourceUsage> {
        self.usage
            .get(&pid)
            .map(|entry| entry.clone())
            .ok_or_else(|| anyhow::anyhow!("Process {} not found", pid))
    }

    pub fn update_usage(&self, pid: u32, usage: ResourceUsage) -> Result<()> {
        self.usage.insert(pid, usage);
        Ok(())
    }

    /// Sample real resource statistics from `/proc/<os_pid>` and update cached usage.
    pub fn sample_os_process(&self, pid: u32, os_pid: u32) -> Result<ResourceUsage> {
        let proc = procfs::process::Process::new(os_pid as i32)
            .with_context(|| format!("open /proc/{os_pid}"))?;
        let stat = proc.stat().with_context(|| format!("read /proc/{os_pid}/stat"))?;

        let ticks_per_sec = procfs::ticks_per_second().max(1);
        let total_ticks = stat.utime.saturating_add(stat.stime);
        let cpu_time_ms = (total_ticks.saturating_mul(1000)) / ticks_per_sec;

        let now = Instant::now();
        let cpu_percent = if let Some(prev) = self.cpu_samples.get(&pid) {
            let elapsed_secs = now.duration_since(prev.sampled_at).as_secs_f64();
            if elapsed_secs > 0.0 {
                let delta_ticks = total_ticks.saturating_sub(prev.total_ticks) as f64;
                ((delta_ticks / ticks_per_sec as f64) / elapsed_secs * 100.0) as f32
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.cpu_samples.insert(
            pid,
            CpuSample {
                total_ticks,
                sampled_at: now,
            },
        );

        let memory_mb = (stat.rss_bytes() / (1024 * 1024)) as u32;
        let num_threads = stat.num_threads.max(0) as u32;
        let num_fds = proc.fd_count().unwrap_or(0) as u32;
        let (io_read_bytes, io_write_bytes) = match proc.io() {
            Ok(io) => (io.read_bytes, io.write_bytes),
            Err(_) => (0, 0),
        };

        let usage = ResourceUsage {
            pid,
            memory_mb,
            cpu_percent,
            cpu_time_ms,
            io_read_bytes,
            io_write_bytes,
            num_threads,
            num_fds,
        };
        self.usage.insert(pid, usage.clone());
        Ok(usage)
    }

    pub fn sample_usage(&self) -> Vec<ResourceUsage> {
        self.usage
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    }

    pub fn check_limits(&self, pid: u32) -> Result<LimitStatus> {
        let usage = self.get_usage(pid)?;
        let limits = self
            .get_limits(pid)
            .ok_or_else(|| anyhow::anyhow!("Limits not found"))?;

        let memory_ok = usage.memory_mb <= limits.memory_limit_mb;
        let threads_ok = usage.num_threads <= limits.max_threads;
        let fds_ok = usage.num_fds <= limits.max_fds;

        Ok(LimitStatus {
            memory_ok,
            threads_ok,
            fds_ok,
            all_ok: memory_ok && threads_ok && fds_ok,
        })
    }

    pub fn all_processes_usage(&self) -> Vec<ResourceUsage> {
        self.sample_usage()
    }
}

/// Read host-wide memory and CPU snapshot from `/proc/meminfo` and `/proc/stat`.
pub fn sample_system_resources() -> Result<serde_json::Value> {
    let mem = Meminfo::new().context("read /proc/meminfo")?;
    let total_mb = mem.mem_total / (1024 * 1024);
    let available_mb = mem.mem_available.unwrap_or(mem.mem_free) / (1024 * 1024);
    let used_mb = total_mb.saturating_sub(available_mb);

    let kstat = KernelStats::new().context("read /proc/stat")?;
    let cpu = &kstat.total;
    let cpu_cores = kstat.cpu_time.len();
    let loadavg = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| {
            let mut parts = s.split_whitespace();
            let one = parts.next()?.parse::<f64>().ok()?;
            let five = parts.next()?.parse::<f64>().ok()?;
            let fifteen = parts.next()?.parse::<f64>().ok()?;
            Some([one, five, fifteen])
        })
        .unwrap_or([0.0, 0.0, 0.0]);

    Ok(serde_json::json!({
        "memory_total_mb": total_mb,
        "memory_available_mb": available_mb,
        "memory_used_mb": used_mb,
        "cpu_cores": cpu_cores,
        "cpu_user_ticks": cpu.user,
        "cpu_system_ticks": cpu.system,
        "cpu_idle_ticks": cpu.idle,
        "load_avg": loadavg,
    }))
}

#[derive(Debug, Clone)]
pub struct LimitStatus {
    pub memory_ok: bool,
    pub threads_ok: bool,
    pub fds_ok: bool,
    pub all_ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resource_manager_init() {
        let rm = ResourceManager::new().unwrap();
        rm.account_process(1001).unwrap();

        let usage = rm.get_usage(1001).unwrap();
        assert_eq!(usage.pid, 1001);
    }

    #[test]
    fn test_resource_limits() {
        let rm = ResourceManager::new().unwrap();
        rm.account_process(1001).unwrap();

        let limits = ResourceLimit {
            memory_limit_mb: 512,
            cpu_shares: 2048,
            ..Default::default()
        };

        rm.set_limits(1001, limits.clone()).unwrap();
        let retrieved = rm.get_limits(1001).unwrap();
        assert_eq!(retrieved.memory_limit_mb, 512);
    }

    #[test]
    fn test_limit_checking() {
        let rm = ResourceManager::new().unwrap();
        rm.account_process(1001).unwrap();

        let status = rm.check_limits(1001).unwrap();
        assert!(status.all_ok);
    }

    #[test]
    fn samples_real_proc_stats_for_current_process() {
        let rm = ResourceManager::new().unwrap();
        rm.account_process(1).unwrap();
        let usage = rm.sample_os_process(1, std::process::id()).unwrap();
        assert!(usage.num_threads >= 1);
        assert!(usage.num_fds >= 1);
    }

    #[test]
    fn samples_system_resources_from_proc() {
        let sys = sample_system_resources().unwrap();
        assert!(sys["memory_total_mb"].as_u64().unwrap() > 0);
        assert!(sys["cpu_cores"].as_u64().unwrap() >= 1);
    }
}
