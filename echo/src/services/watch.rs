//! Says when the network, the battery, the clock or the sound output changes.
//!
//! Until 2026-12-29 nothing did: the desktop asked every 30 seconds, so Wi-Fi
//! that was up, or a charger that was in, showed long after it was true. The
//! kernel announces the first three on sockets, and PipeWire the last through
//! `pactl subscribe`. An announcement only says "look again": the services'
//! own readings are what is sent, and only when they differ from the last.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tracing::{debug, warn};

use super::audio::{AudioService, AUDIO_IFACE, SIGNAL_INPUT_CHANGED, SIGNAL_OUTPUT_CHANGED, SIGNAL_VOLUME_CHANGED};
use super::time::{SIGNAL_CLOCK_CHANGED, TIME_IFACE};
use super::{NetworkService, PowerService};
use crate::IPCBus;

pub const NETWORK_IFACE: &str = "org.pyxis.network";
pub const SIGNAL_STATUS_CHANGED: &str = "StatusChanged";
pub const POWER_IFACE: &str = "org.pyxis.power";
pub const SIGNAL_BATTERY_CHANGED: &str = "BatteryChanged";

/// A change comes as several announcements (link, address, route): they are
/// read together, this long after the first.
const SETTLE: Duration = Duration::from_millis(120);
/// Read anyway this often, for a driver that doesn't announce.
const ANYWAY: Duration = Duration::from_secs(30);

pub fn start(bus: &Arc<IPCBus>) {
    let runtime = tokio::runtime::Handle::current();
    let kernel_bus = bus.clone();
    let spawned = std::thread::Builder::new().name("watch-kernel".into()).spawn(move || {
        watch_kernel(|interface, signal, body| {
            if let Err(e) = runtime.block_on(kernel_bus.emit_signal(interface, signal, body)) {
                warn!("{interface}.{signal} was not sent: {e}");
            }
        })
    });
    if let Err(e) = spawned {
        warn!("nothing announces the network and the battery: {e}");
    }
    tokio::spawn(watch_sound(bus.clone()));
}

/// The last reading of one thing, so that only a change is told.
#[derive(Default)]
struct Told(Option<Value>);

impl Told {
    /// `now` if it is news. The first reading is: whoever asked earlier may
    /// have been told something else.
    fn news(&mut self, now: Option<Value>) -> Option<Value> {
        let now = now?;
        if self.0.as_ref() == Some(&now) {
            return None;
        }
        self.0 = Some(now.clone());
        Some(now)
    }
}

/// Runs for as long as Echo does, on its own thread: the readings are files
/// and one short command.
fn watch_kernel(tell: impl Fn(&str, &str, Value)) {
    let routes = netlink(libc::NETLINK_ROUTE, (libc::RTMGRP_LINK | libc::RTMGRP_IPV4_ROUTE) as u32);
    let devices = netlink(libc::NETLINK_KOBJECT_UEVENT, 1);
    let clock = clock_step_timer();
    let (mut network, mut battery) = (Told::default(), Told::default());
    let (mut read_network, mut read_battery) = (true, true);
    loop {
        if read_network {
            if let Some(now) = network.news(NetworkService::get_status().ok()) {
                tell(NETWORK_IFACE, SIGNAL_STATUS_CHANGED, now);
            }
        }
        if read_battery {
            if let Some(now) = battery.news(PowerService::get_battery_status().ok()) {
                tell(POWER_IFACE, SIGNAL_BATTERY_CHANGED, now);
            }
        }
        let mut ready = wait([&routes, &devices, &clock], ANYWAY);
        (read_network, read_battery) = (ready == [false; 3], ready == [false; 3]);
        // Everything that is waiting, and what follows it closely.
        let mut settled = false;
        while ready != [false; 3] {
            if ready[0] {
                read_network = true;
                drain(&routes, |_| {});
            }
            if ready[1] {
                drain(&devices, |event| read_battery |= is_power_supply(event));
            }
            if ready[2] && clock_stepped(&clock) {
                tell(TIME_IFACE, SIGNAL_CLOCK_CHANGED, json!({}));
            }
            if settled || !(read_network || read_battery) {
                break;
            }
            std::thread::sleep(SETTLE);
            settled = true;
            ready = wait([&routes, &devices, &clock], Duration::ZERO);
        }
    }
}

/// A uevent is `ACTION@path`, then `KEY=value` strings, each ended by a zero.
fn is_power_supply(event: &[u8]) -> bool {
    event.split(|b| *b == 0).any(|part| part == b"SUBSYSTEM=power_supply")
}

/// A socket the kernel writes its announcements for `groups` to.
fn netlink(protocol: i32, groups: u32) -> Option<OwnedFd> {
    // SAFETY: plain socket calls; the address is a zeroed sockaddr_nl of the
    // length given, and the descriptor is owned from the moment it exists.
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, protocol);
        if fd < 0 {
            warn!("netlink {protocol}: {}", std::io::Error::last_os_error());
            return None;
        }
        let socket = OwnedFd::from_raw_fd(fd);
        let mut address: libc::sockaddr_nl = std::mem::zeroed();
        address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        address.nl_groups = groups;
        let length = std::mem::size_of_val(&address) as libc::socklen_t;
        if libc::bind(fd, std::ptr::addr_of!(address).cast(), length) != 0 {
            warn!("netlink {protocol}: {}", std::io::Error::last_os_error());
            return None;
        }
        Some(socket)
    }
}

/// Which of `fds` have something, or none of them after `limit`.
fn wait(fds: [&Option<OwnedFd>; 3], limit: Duration) -> [bool; 3] {
    let mut polled = fds.map(|fd| libc::pollfd {
        // poll skips a negative descriptor.
        fd: fd.as_ref().map_or(-1, |fd| fd.as_raw_fd()) as RawFd,
        events: libc::POLLIN,
        revents: 0,
    });
    // SAFETY: `polled` is an array of the length given.
    let count = unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, limit.as_millis() as i32) };
    if count < 0 {
        // Interrupted; never a busy loop if it is something else.
        std::thread::sleep(SETTLE);
        return [false; 3];
    }
    polled.map(|fd| fd.revents != 0)
}

/// Read all that waits. An overrun (ENOBUFS) lost messages, not the change:
/// what they were about is read afterwards anyway.
fn drain(fd: &Option<OwnedFd>, mut each: impl FnMut(&[u8])) {
    let Some(fd) = fd else { return };
    let mut buffer = [0u8; 16 * 1024];
    loop {
        // SAFETY: reads at most the buffer's length into it.
        let read = unsafe { libc::recv(fd.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len(), 0) };
        if read > 0 {
            each(&buffer[..read as usize]);
        } else if read == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOBUFS) {
            return;
        }
    }
}

/// A timer that never comes due, and reads as cancelled when the clock is
/// set (by the time server, usually) rather than running on.
fn clock_step_timer() -> Option<OwnedFd> {
    // SAFETY: the descriptor is owned from the moment it exists.
    let timer = unsafe {
        let fd = libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK);
        (fd >= 0).then(|| OwnedFd::from_raw_fd(fd))
    };
    arm(timer.as_ref()?).then_some(timer?)
}

fn arm(timer: &OwnedFd) -> bool {
    // SAFETY: a zeroed itimerspec is valid, and it outlives the call.
    unsafe {
        let mut far: libc::itimerspec = std::mem::zeroed();
        far.it_value.tv_sec = libc::time_t::from(i32::MAX) * 4;
        libc::timerfd_settime(
            timer.as_raw_fd(),
            libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET,
            &far,
            std::ptr::null_mut(),
        ) == 0
    }
}

fn clock_stepped(timer: &Option<OwnedFd>) -> bool {
    let Some(timer) = timer else { return false };
    let mut count = [0u8; 8];
    // SAFETY: reads at most eight bytes into eight.
    let read = unsafe { libc::read(timer.as_raw_fd(), count.as_mut_ptr().cast(), count.len()) };
    let cancelled = read < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ECANCELED);
    arm(timer);
    cancelled
}

/// What a line of `pactl subscribe` asks to be read again.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
struct Sound {
    volume: bool,
    devices: bool,
}

/// `Event 'change' on sink #56`. Streams (`sink-input`) and clients come and
/// go with every sound, and our own readings are clients too: not those.
fn sound_event(line: &str) -> Sound {
    let Some((event, object)) = line.strip_prefix("Event '").and_then(|rest| rest.split_once("' on ")) else {
        return Sound::default();
    };
    match object.split(' ').next().unwrap_or("") {
        // Headphones going in change the card, and with it the sink's level.
        "server" | "card" => Sound { volume: true, devices: true },
        "sink" => Sound { volume: true, devices: event != "change" },
        "source" => Sound { volume: false, devices: event != "change" },
        _ => Sound::default(),
    }
}

/// Follows PipeWire: the volume another program set, headphones put in.
async fn watch_sound(bus: Arc<IPCBus>) {
    let (mut volume, mut outputs, mut inputs) = (Told::default(), Told::default(), Told::default());
    loop {
        // Ends when PipeWire does, and at once while it isn't up yet.
        let child = super::sound::as_session_user("pactl")
            .arg("subscribe")
            .env("LC_ALL", "C")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn();
        match child {
            Ok(mut child) => {
                if let Some(stdout) = child.stdout.take() {
                    let mut lines = BufReader::new(stdout).lines();
                    let mut due = Sound { volume: true, devices: true };
                    loop {
                        let next = if due == Sound::default() {
                            Ok(lines.next_line().await)
                        } else {
                            tokio::time::timeout(SETTLE, lines.next_line()).await
                        };
                        match next {
                            Ok(Ok(Some(line))) => {
                                let more = sound_event(&line);
                                due.volume |= more.volume;
                                due.devices |= more.devices;
                            }
                            Ok(_) => break,
                            Err(_) => {
                                read_sound(&bus, due, &mut volume, &mut outputs, &mut inputs).await;
                                due = Sound::default();
                            }
                        }
                    }
                }
                let _ = child.kill().await;
            }
            Err(e) => debug!("pactl: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn read_sound(bus: &IPCBus, due: Sound, volume: &mut Told, outputs: &mut Told, inputs: &mut Told) {
    let mut news = Vec::new();
    if due.volume {
        let now = AudioService::volume().await.ok().and_then(|v| serde_json::to_value(v).ok());
        news.push((SIGNAL_VOLUME_CHANGED, volume.news(now)));
    }
    if due.devices {
        let list = |list: anyhow::Result<Vec<super::audio::Output>>, name: &str| list.ok().map(|l| json!({ name: l }));
        news.push((SIGNAL_OUTPUT_CHANGED, outputs.news(list(AudioService::outputs().await, "outputs"))));
        news.push((SIGNAL_INPUT_CHANGED, inputs.news(list(AudioService::inputs().await, "inputs"))));
    }
    for (signal, body) in news {
        if let Some(body) = body {
            if let Err(e) = bus.emit_signal(AUDIO_IFACE, signal, body).await {
                warn!("audio {signal} was not sent: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_is_news() {
        let mut told = Told::default();
        let up = json!({ "connected": true, "ssid": "Home" });
        assert_eq!(told.news(Some(up.clone())), Some(up.clone()));
        assert_eq!(told.news(Some(up.clone())), None);
        assert_eq!(told.news(None), None, "a failed reading says nothing");
        assert_eq!(told.news(Some(up.clone())), None, "and forgets nothing");
        let down = json!({ "connected": false, "ssid": "" });
        assert_eq!(told.news(Some(down.clone())), Some(down));
        assert_eq!(told.news(Some(up.clone())), Some(up));
    }

    #[test]
    fn a_battery_event_is_told_from_the_others() {
        let event = |subsystem: &str| format!("change@/devices/x\0ACTION=change\0SUBSYSTEM={subsystem}\0SEQNUM=9\0");
        assert!(is_power_supply(event("power_supply").as_bytes()));
        assert!(!is_power_supply(event("block").as_bytes()));
        assert!(!is_power_supply(b"change@/devices/SUBSYSTEM=power_supply/x\0SUBSYSTEM=net\0"));
        assert!(!is_power_supply(b""));
    }

    #[test]
    fn sound_events_ask_for_what_they_change() {
        let all = Sound { volume: true, devices: true };
        assert_eq!(sound_event("Event 'change' on card #41"), all);
        assert_eq!(sound_event("Event 'change' on server"), all);
        assert_eq!(sound_event("Event 'new' on sink #56"), all);
        assert_eq!(sound_event("Event 'change' on sink #56"), Sound { volume: true, devices: false });
        assert_eq!(sound_event("Event 'remove' on source #57"), Sound { volume: false, devices: true });
        for nothing in ["Event 'new' on sink-input #80", "Event 'new' on client #81", "Connection terminated", ""] {
            assert_eq!(sound_event(nothing), Sound::default(), "{nothing}");
        }
    }

    #[test]
    fn a_wait_ends_when_the_kernel_speaks() {
        // A pipe stands in for one of the sockets: neither needs the kernel to
        // do anything at a set time.
        let (read, write) = std::io::pipe().expect("a pipe");
        let read = Some(OwnedFd::from(read));
        assert_eq!(wait([&None, &read, &None], Duration::from_millis(20)), [false; 3]);
        std::io::Write::write_all(&mut { write }, b"change").expect("written");
        assert_eq!(wait([&None, &read, &None], Duration::from_secs(20)), [false, true, false]);
    }

    #[test]
    fn the_clock_timer_is_quiet_while_the_clock_runs_on() {
        let timer = clock_step_timer();
        assert!(timer.is_some());
        assert_eq!(wait([&None, &None, &timer], Duration::from_millis(20)), [false; 3]);
        assert!(!clock_stepped(&timer));
    }
}
