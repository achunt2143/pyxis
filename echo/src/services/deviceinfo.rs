//! Device Information Service
//! 
//! Provides system and hardware information using standard Linux utilities.

use serde_json::{json, Value};
use anyhow::{Result, anyhow};
use std::process::Command;

pub struct DeviceInfoService;

impl DeviceInfoService {
    /// The OS facts, from `/etc/os-release` (the image's one source: NAME,
    /// VERSION_ID, BUILD_ID and `PYXIS_CHANNEL` are written by the build from
    /// `./VERSION`). `PYXIS_OS_RELEASE` points the read at another file, for
    /// tests. With no file, `name` is `uname -s`, as it was before.
    ///
    /// `name`, `version` and `build` are the fields that were always here;
    /// `id`, `pretty_name`, `channel` and `version_name` are new.
    pub fn get_os() -> Result<Value> {
        let path = std::env::var("PYXIS_OS_RELEASE").unwrap_or_else(|_| "/etc/os-release".to_string());
        let release = std::fs::read_to_string(&path)
            .map(|text| parse_os_release(&text))
            .unwrap_or_default();
        Ok(os_info(&release, uname_s()))
    }

    pub fn get_kernel() -> Result<Value> {
        let release = Command::new("uname").arg("-r").output()
            .map_err(|e| anyhow!("Failed to get kernel release: {}", e))?;
        let version = Command::new("uname").arg("-v").output()
            .map_err(|e| anyhow!("Failed to get kernel version: {}", e))?;
        let name = Command::new("uname").arg("-s").output()
            .map_err(|e| anyhow!("Failed to get kernel name: {}", e))?;

        Ok(json!({
            "name": String::from_utf8_lossy(&name.stdout).trim().to_string(),
            "release": String::from_utf8_lossy(&release.stdout).trim().to_string(),
            "version": String::from_utf8_lossy(&version.stdout).trim().to_string()
        }))
    }

    pub fn get_model() -> Result<Value> {
        // Try /sys/class/dmi/id/product_name
        if let Ok(model) = std::fs::read_to_string("/sys/class/dmi/id/product_name") {
            return Ok(json!({
                "name": model.trim().to_string()
            }));
        }

        Ok(json!({
            "name": "Unknown"
        }))
    }

    pub fn get_manufacturer() -> Result<Value> {
        if let Ok(mfg) = std::fs::read_to_string("/sys/class/dmi/id/sys_vendor") {
            return Ok(json!({
                "name": mfg.trim().to_string()
            }));
        }

        Ok(json!({
            "name": "Unknown"
        }))
    }

    pub fn get_serial() -> Result<Value> {
        if let Ok(serial) = std::fs::read_to_string("/sys/class/dmi/id/product_serial") {
            return Ok(json!({
                "serial": serial.trim().to_string()
            }));
        }

        Ok(json!({
            "serial": "N/A"
        }))
    }

    pub fn get_hardware() -> Result<Value> {
        if let Ok(hardware) = std::fs::read_to_string("/sys/class/dmi/id/board_name") {
            return Ok(json!({
                "hardware": hardware.trim().to_string(),
                "revision": get_hardware_revision()?
            }));
        }

        Ok(json!({
            "hardware": "Unknown",
            "revision": "N/A"
        }))
    }

    pub fn get_uuid() -> Result<Value> {
        // Use /etc/machine-id or /proc/sys/kernel/random/uuid
        if let Ok(uuid) = std::fs::read_to_string("/etc/machine-id") {
            return Ok(json!({
                "uuid": uuid.trim().to_string()
            }));
        }

        // Fallback to generating one
        let output = Command::new("uuidgen")
            .output()
            .map_err(|_| anyhow!("Failed to generate UUID"))?;

        Ok(json!({
            "uuid": String::from_utf8_lossy(&output.stdout).trim().to_string()
        }))
    }

    pub fn get_hostname() -> Result<Value> {
        let output = Command::new("hostname")
            .output()
            .map_err(|e| anyhow!("Failed to get hostname: {}", e))?;
        
        let hostname = String::from_utf8_lossy(&output.stdout).trim().to_string();

        Ok(json!({
            "hostname": hostname,
            "domain": get_domain()?
        }))
    }

    pub fn get_memory_info() -> Result<Value> {
        let meminfo = std::fs::read_to_string("/proc/meminfo")
            .map_err(|e| anyhow!("Failed to read /proc/meminfo: {}", e))?;

        let mut total = 0u64;
        let mut available = 0u64;

        for line in meminfo.lines() {
            if line.starts_with("MemTotal:") {
                if let Some(val) = parse_meminfo_line(line) {
                    total = val * 1024;
                }
            }
            if line.starts_with("MemAvailable:") {
                if let Some(val) = parse_meminfo_line(line) {
                    available = val * 1024;
                }
            }
        }

        Ok(json!({
            "total": total,
            "available": available,
            "used": total - available
        }))
    }

    /// How full the device is, or the filesystem at `mount` when one is named.
    ///
    /// The device's own storage is what `/var` is on. `/` is only the read-only copy of the
    /// system on an installed Pyxis: 3 GB, whatever the drive, and nothing of the user's.
    pub fn get_storage_info(mount: Option<&str>) -> Result<Value> {
        let measured = mount.unwrap_or("/var");
        let mount = mount.unwrap_or("/");

        let output = Command::new("df")
            .arg("-B1")
            .arg(measured)
            .output()
            .map_err(|e| anyhow!("Failed to get storage info: {}", e))?;

        let df_output = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<&str> = df_output.lines().collect();

        if lines.len() < 2 {
            return Err(anyhow!("Invalid df output"));
        }

        let parts: Vec<&str> = lines[1].split_whitespace().collect();
        if parts.len() < 4 {
            return Err(anyhow!("Invalid df format"));
        }

        let total: u64 = parts[1].parse().unwrap_or(0);
        let used: u64 = parts[2].parse().unwrap_or(0);
        let available: u64 = parts[3].parse().unwrap_or(0);

        Ok(json!({
            "total": total,
            "used": used,
            "available": available,
            "mount": mount
        }))
    }

    pub fn get_cpu_info() -> Result<Value> {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo")
            .map_err(|e| anyhow!("Failed to read /proc/cpuinfo: {}", e))?;

        let mut model = String::new();
        let mut frequency = String::new();

        for line in cpuinfo.lines() {
            if line.starts_with("model name") && model.is_empty() {
                if let Some(val) = line.split(':').nth(1) {
                    model = val.trim().to_string();
                }
            }
            if line.starts_with("cpu MHz") && frequency.is_empty() {
                if let Some(val) = line.split(':').nth(1) {
                    frequency = format!("{} MHz", val.trim());
                }
            }
        }

        // Count should be divided by number of cores per processor, but this is simplified
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);

        Ok(json!({
            "count": cpus,
            "model": model,
            "frequency": frequency
        }))
    }
}

/// `uname -s`, or "Linux" when there is no `uname`.
fn uname_s() -> String {
    Command::new("uname")
        .arg("-s")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Linux".to_string())
}

/// `KEY=value` lines of an os-release file: quotes stripped, comments and
/// lines without `=` skipped.
pub(crate) fn parse_os_release(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                .unwrap_or(v);
            out.insert(k.trim().to_string(), v.to_string());
        }
    }
    out
}

/// The `getOS` answer from parsed os-release fields.
pub(crate) fn os_info(release: &std::collections::BTreeMap<String, String>, uname: String) -> Value {
    let get = |k: &str| {
        release
            .get(k)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    let unknown = || "Unknown".to_string();
    json!({
        "name": get("NAME").unwrap_or(uname),
        "version": get("VERSION_ID").unwrap_or_else(unknown),
        "build": get("BUILD_ID").unwrap_or_else(unknown),
        "id": get("ID").unwrap_or_else(unknown),
        "pretty_name": get("PRETTY_NAME").unwrap_or_else(unknown),
        "version_name": get("VERSION").unwrap_or_else(unknown),
        "channel": get("PYXIS_CHANNEL").unwrap_or_else(unknown),
    })
}

fn get_hardware_revision() -> Result<String> {
    if let Ok(revision) = std::fs::read_to_string("/sys/class/dmi/id/board_version") {
        return Ok(revision.trim().to_string());
    }
    Ok("N/A".to_string())
}

fn get_domain() -> Result<String> {
    let output = Command::new("dnsdomainname")
        .output();

    match output {
        Ok(out) => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Err(_) => Ok("localdomain".to_string()),
    }
}

fn parse_meminfo_line(line: &str) -> Option<u64> {
    line.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
}


#[cfg(test)]
mod os_release_tests {
    use super::*;

    #[test]
    fn os_info_reads_pyxis_os_release() {
        let text = "NAME=\"Pyxis\"\nPRETTY_NAME=\"Pyxis 0.6.0-alpha6\"\nID=pyxis\nID_LIKE=debian\n\
                    VERSION=\"0.6.0-alpha6\"\nVERSION_ID=\"0.6.0-alpha6\"\nBUILD_ID=\"20261127-abc1234\"\n\
                    PYXIS_CHANNEL=\"dev\"\n# comment\n";
        let info = os_info(&parse_os_release(text), "Linux".into());
        assert_eq!(info["name"], "Pyxis");
        assert_eq!(info["version"], "0.6.0-alpha6");
        assert_eq!(info["build"], "20261127-abc1234");
        assert_eq!(info["channel"], "dev");
        assert_eq!(info["id"], "pyxis");
        assert_eq!(info["pretty_name"], "Pyxis 0.6.0-alpha6");
    }

    #[test]
    fn os_info_without_a_file_keeps_the_old_shape() {
        let info = os_info(&Default::default(), "Linux".into());
        assert_eq!(info["name"], "Linux");
        assert_eq!(info["version"], "Unknown");
        assert_eq!(info["build"], "Unknown");
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    /// Settings showed the 3 GB system copy as the whole device on every installed Pyxis.
    #[test]
    fn the_device_is_the_storage_that_var_is_on() {
        let device = DeviceInfoService::get_storage_info(None).unwrap();
        let var = DeviceInfoService::get_storage_info(Some("/var")).unwrap();
        assert_eq!(device["total"], var["total"]);
        assert_eq!(device["mount"], "/");
        assert_eq!(var["mount"], "/var");
    }
}
