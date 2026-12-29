//! Power Management Service
//!
//! Provides power control and battery status information.
//!
//! Targets systemd (`systemctl poweroff` / `systemctl reboot`) when PID 1 is
//! systemd (`/run/systemd/system` exists), and keeps `busybox poweroff`/
//! `reboot` as fallback outside systemd (for legacy or container runs).

use serde_json::{json, Value};
use anyhow::{Result, anyhow};
use std::path::Path;
use std::process::Command;

/// Kernel entry point for suspend-to-RAM.
const POWER_STATE: &str = "/sys/power/state";
const NO_SLEEP: &str = "/usr/lib/pyxis/no-sleep";
const SYSTEMD_BOOTED_MARKER: &str = "/run/systemd/system";

#[derive(Debug, Clone, PartialEq, Eq)]
struct HaltCommandSpec {
    program: &'static str,
    args: Vec<String>,
}

fn is_systemd_booted() -> bool {
    Path::new(SYSTEMD_BOOTED_MARKER).exists()
}

fn halt_command_spec(action: &str, delay: Option<u64>, systemd: bool) -> HaltCommandSpec {
    if systemd {
        let mut args = Vec::new();
        if let Some(secs) = delay.filter(|d| *d > 0) {
            args.push("-c".to_string());
            args.push(format!("sleep {secs} && systemctl --no-wall {action}"));
            return HaltCommandSpec {
                program: "sh",
                args,
            };
        }
        // No broadcast to the terminals: it lands on tty1, which shows for a
        // moment between Evo and the shutdown splash.
        args.push("--no-wall".to_string());
        args.push(action.to_string());
        HaltCommandSpec {
            program: "systemctl",
            args,
        }
    } else {
        let mut args = vec![action.to_string()];
        if let Some(secs) = delay.filter(|d| *d > 0) {
            args.push("-d".to_string());
            args.push(secs.to_string());
        }
        HaltCommandSpec {
            program: "busybox",
            args,
        }
    }
}

pub struct PowerService;

impl PowerService {
    pub fn shutdown(delay: Option<u64>) -> Result<Value> {
        let closed = crate::services::AppHost::global()
            .close_all_for_shutdown(std::time::Duration::from_millis(1500));
        if closed > 0 {
            tracing::info!(
                "Gracefully closed {} running app session(s) before shutdown",
                closed
            );
        }
        run_halt("poweroff", delay)?;

        Ok(json!({
            "success": true,
            "action": "shutdown",
            "delay": delay
        }))
    }

    pub fn reboot(delay: Option<u64>) -> Result<Value> {
        let closed = crate::services::AppHost::global()
            .close_all_for_shutdown(std::time::Duration::from_millis(1500));
        if closed > 0 {
            tracing::info!(
                "Gracefully closed {} running app session(s) before reboot",
                closed
            );
        }
        run_halt("reboot", delay)?;

        Ok(json!({
            "success": true,
            "action": "reboot",
            "delay": delay
        }))
    }

    /// Suspend-to-RAM via `/sys/power/state`.
    ///
    /// Returns a structured `supported: false` rather than a spurious success
    /// when the kernel offers no suitable sleep state -- which is the common
    /// case under QEMU. A caller needs to be able to tell "asleep" from
    /// "silently did nothing", and the old `systemctl suspend` shell-out
    /// reported success either way.
    pub fn sleep() -> Result<Value> {
        // A machine that is known not to wake up again says so in its image.
        if let Ok(reason) = std::fs::read_to_string(NO_SLEEP) {
            return Ok(json!({
                "success": false,
                "supported": false,
                "action": "sleep",
                "error": reason.trim()
            }));
        }
        let states = std::fs::read_to_string(POWER_STATE).map_err(|e| {
            anyhow!("Suspend is unsupported: {} is unreadable ({})", POWER_STATE, e)
        })?;

        // "mem" is suspend-to-RAM; "freeze" (suspend-to-idle) is the fallback
        // every kernel with CONFIG_SUSPEND offers even without platform support.
        let target = ["mem", "freeze"]
            .into_iter()
            .find(|state| states.split_whitespace().any(|s| s == *state));

        let Some(target) = target else {
            return Ok(json!({
                "success": false,
                "supported": false,
                "action": "sleep",
                "error": format!(
                    "no supported sleep state in {} (available: {})",
                    POWER_STATE,
                    states.trim()
                )
            }));
        };

        std::fs::write(POWER_STATE, target)
            .map_err(|e| anyhow!("Failed to enter {} suspend: {}", target, e))?;

        Ok(json!({
            "success": true,
            "supported": true,
            "action": "sleep",
            "state": target
        }))
    }

    pub fn wake() -> Result<Value> {
        // Wake is implicit - send a signal or activate the system
        // This might require hardware-specific implementation
        Ok(json!({
            "success": true,
            "action": "wake"
        }))
    }

    /// Battery level and charge state, and whether there is power from outside:
    /// a battery that has had enough stops charging with the cable still in (the
    /// Galaxy Book2's at 86%). `present: false` on a machine with
    /// no battery (a desktop, or the QEMU target, where `/sys/class/power_supply`
    /// is typically empty).
    ///
    /// "No battery" is reported explicitly rather than as a plausible-looking
    /// number: this used to fall back to a hardcoded 50% and a constant 40°C
    /// temperature, so the shell drew a half-full battery icon on hardware
    /// that has none.
    pub fn get_battery_status() -> Result<Value> {
        let reading = read_battery(Path::new("/sys/class/power_supply"));
        Ok(json!({
            "present": reading.battery.is_some(),
            "level": reading.battery.map(|(level, _)| level),
            "charging": reading.battery.is_some_and(|(_, charging)| charging),
            "plugged": reading.plugged
        }))
    }

    pub fn set_screen_brightness(brightness: u32) -> Result<Value> {
        if brightness > 100 {
            return Err(anyhow!("Brightness must be 0-100"));
        }

        // Previously this piped nothing into `tee` (no stdin was ever
        // attached) and then reported success if the *process spawned* --
        // so it always claimed to work and never changed the backlight.
        let Some(backlight) = backlight_device() else {
            return Ok(json!({
                "success": false,
                "supported": false,
                "brightness": brightness,
                "error": "no backlight device under /sys/class/backlight"
            }));
        };

        let max = std::fs::read_to_string(backlight.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .ok_or_else(|| anyhow!("Backlight {} reports no max_brightness", backlight.display()))?;

        let scaled = backlight_level(brightness, max);
        std::fs::write(backlight.join("brightness"), scaled.to_string())
            .map_err(|e| anyhow!("Failed to set brightness on {}: {}", backlight.display(), e))?;

        Ok(json!({
            "success": true,
            "supported": true,
            "brightness": brightness
        }))
    }

    pub fn get_screen_brightness() -> Result<Value> {
        let Some(backlight) = backlight_device() else {
            return Ok(json!({
                "brightness": Value::Null,
                "supported": false
            }));
        };

        let read = |name: &str| {
            std::fs::read_to_string(backlight.join(name))
                .ok()
                .and_then(|s| s.trim().parse::<f32>().ok())
        };

        let brightness = match (read("brightness"), read("max_brightness")) {
            (Some(current), Some(max)) if max > 0.0 => ((current / max) * 100.0).round() as u32,
            _ => {
                return Ok(json!({
                    "brightness": Value::Null,
                    "supported": false
                }))
            }
        };

        Ok(json!({
            "brightness": brightness,
            "supported": true
        }))
    }

    pub fn set_screen_timeout(timeout: u64) -> Result<Value> {
        // Set using xset if X11 is available
        Command::new("xset")
            .args(&["dpms", "s", &timeout.to_string()])
            .output()
            .ok();

        Ok(json!({
            "success": true,
            "timeout": timeout
        }))
    }

    pub fn get_screen_timeout() -> Result<Value> {
        // This varies by display server; return a default for now
        Ok(json!({
            "timeout": 300
        }))
    }
}

/// Ask systemd (when PID 1) or BusyBox init (fallback) to halt or reboot.
fn run_halt(action: &str, delay: Option<u64>) -> Result<()> {
    let spec = halt_command_spec(action, delay, is_systemd_booted());
    let mut command = Command::new(spec.program);
    command.args(&spec.args);

    if spec.program == "sh" {
        command
            .spawn()
            .map_err(|e| anyhow!("Failed to schedule delayed `{}`: {}", action, e))?;
        return Ok(());
    }

    let output = command
        .output()
        .map_err(|e| anyhow!("Failed to run `{} {}`: {}", spec.program, spec.args.join(" "), e))?;

    if !output.status.success() {
        return Err(anyhow!(
            "`{} {}` failed: {}",
            spec.program,
            spec.args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(())
}

/// Never quite off: 0 is black on some screens, the slider to undo it included.
fn backlight_level(percent: u32, max: u32) -> u32 {
    ((percent as f32 / 100.0 * max as f32).round() as u32).max(max.div_ceil(50))
}

/// First backlight device the kernel exposes.
///
/// Not hardcoded to `intel_backlight`: that path exists only on Intel
/// integrated graphics, so on anything else the old code silently read and
/// wrote nothing.
fn backlight_device() -> Option<std::path::PathBuf> {
    std::fs::read_dir("/sys/class/backlight")
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| path.join("max_brightness").exists())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Supplies {
    /// Level and whether it is charging.
    battery: Option<(u32, bool)>,
    /// A charger, or a powered USB-C port, says it is giving power.
    plugged: bool,
}

/// `root` is `/sys/class/power_supply`.
fn read_battery(root: &Path) -> Supplies {
    let mut found = Supplies::default();
    let Ok(supplies) = std::fs::read_dir(root) else {
        return found;
    };
    for path in supplies.filter_map(|entry| Some(entry.ok()?.path())) {
        let read = |name: &str| {
            std::fs::read_to_string(path.join(name)).map(|s| s.trim().to_string()).unwrap_or_default()
        };
        // A mouse's or a pen's own battery.
        if read("scope") == "Device" {
            continue;
        }
        if read("type") != "Battery" {
            found.plugged |= read("online").parse::<u32>().is_ok_and(|online| online > 0);
        } else if let (None, Ok(level)) = (found.battery, read("capacity").parse()) {
            let status = read("status");
            found.battery = Some((level, status == "Charging" || status == "Full"));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_darkest_brightness_can_still_be_seen() {
        assert_eq!(backlight_level(100, 1023), 1023);
        assert_eq!(backlight_level(50, 1023), 512);
        assert_eq!(backlight_level(0, 1023), 21);
        assert_eq!(backlight_level(0, 7), 1);
    }

    #[test]
    fn a_battery_that_had_enough_is_still_plugged_in() {
        let root = tempfile::tempdir().unwrap();
        let supply = |name: &str, files: &[(&str, &str)]| {
            let dir = root.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, value) in files {
                std::fs::write(dir.join(file), format!("{value}\n")).unwrap();
            }
        };
        assert_eq!(read_battery(root.path()), Supplies::default());
        assert_eq!(read_battery(Path::new("/nowhere")), Supplies::default());
        supply("mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity", "12"), ("status", "Discharging")]);
        assert_eq!(read_battery(root.path()).battery, None);
        supply("charger", &[("type", "Mains"), ("online", "1")]);
        supply("port", &[("type", "USB"), ("online", "0")]);
        supply("battery", &[("type", "Battery"), ("capacity", "86"), ("status", "Not charging")]);
        assert_eq!(read_battery(root.path()), Supplies { battery: Some((86, false)), plugged: true });
        supply("charger", &[("online", "0")]);
        supply("battery", &[("capacity", "85"), ("status", "Discharging")]);
        assert_eq!(read_battery(root.path()), Supplies { battery: Some((85, false)), plugged: false });
        supply("port", &[("online", "1")]);
        supply("battery", &[("status", "Charging")]);
        assert_eq!(read_battery(root.path()), Supplies { battery: Some((85, true)), plugged: true });
    }

    #[test]
    fn halt_command_spec_uses_systemctl_under_systemd() {
        assert_eq!(
            halt_command_spec("poweroff", None, true),
            HaltCommandSpec {
                program: "systemctl",
                args: vec!["--no-wall".into(), "poweroff".into()],
            }
        );
        assert_eq!(
            halt_command_spec("reboot", Some(0), true),
            HaltCommandSpec {
                program: "systemctl",
                args: vec!["--no-wall".into(), "reboot".into()],
            }
        );
        assert_eq!(
            halt_command_spec("reboot", Some(3), true),
            HaltCommandSpec {
                program: "sh",
                args: vec!["-c".into(), "sleep 3 && systemctl --no-wall reboot".into()],
            }
        );
    }

    #[test]
    fn halt_command_spec_uses_busybox_fallback() {
        assert_eq!(
            halt_command_spec("poweroff", None, false),
            HaltCommandSpec {
                program: "busybox",
                args: vec!["poweroff".into()],
            }
        );
        assert_eq!(
            halt_command_spec("poweroff", Some(5), false),
            HaltCommandSpec {
                program: "busybox",
                args: vec!["poweroff".into(), "-d".into(), "5".into()],
            }
        );
    }
}
