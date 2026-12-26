//! Load and delay meter for `scripts/serial-tests/perf-stress.txt`. An example,
//! not a binary, so no image ships it.
//!
//!   stress bus CONNS SECS SERVICE METHOD [JSON]  CONNS clients calling flat out
//!   stress watch SECS SERVICE METHOD [JSON]      one call every 50 ms: what an app waits
//!   stress frames SECS                           a window redrawn on every frame callback:
//!                                                the gaps are what a person sees as stutter
//!
//! Every line ends in the same figures, in milliseconds.

use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

use pyxis_echo::EchoClient;
use serde_json::{json, Value};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_buffer, wl_callback, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface},
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

fn report(what: &str, mut ms: Vec<f64>, secs: f64, errors: usize) {
    ms.sort_by(f64::total_cmp);
    if ms.is_empty() {
        println!("STRESS {what} n=0 errors={errors}");
        return;
    }
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    let over = |limit: f64| ms.iter().filter(|m| **m > limit).count();
    println!(
        "STRESS {what} n={} per_s={:.0} p50={:.1} p95={:.1} p99={:.1} max={:.1} over50={} over100={} over500={} errors={errors}",
        ms.len(), ms.len() as f64 / secs, at(0.5), at(0.95), at(0.99), ms[ms.len() - 1], over(50.0), over(100.0), over(500.0),
    );
}

async fn calls(secs: u64, every: Option<Duration>, service: String, method: String, args: Value) -> (Vec<f64>, usize) {
    let client = EchoClient::connect().await.expect("connect to Echo");
    let end = Instant::now() + Duration::from_secs(secs);
    let (mut ms, mut errors) = (Vec::new(), 0);
    while Instant::now() < end {
        let t = Instant::now();
        let r = client.call_method(&service, &service, &method, args.clone()).await;
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
        if let Err(e) = r {
            errors += 1;
            if errors == 1 {
                eprintln!("first error: {e:#}");
            }
        }
        if let Some(rest) = every.and_then(|e| e.checked_sub(t.elapsed())) {
            tokio::time::sleep(rest).await;
        }
    }
    (ms, errors)
}

#[derive(Default)]
struct Win {
    configured: bool,
    frame: bool,
}
macro_rules! ignore {
    ($($i:ty: $d:ty),*) => {$(impl Dispatch<$i, $d> for Win {
        fn event(_: &mut Self, _: &$i, _: <$i as Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {}
    })*};
}
ignore!(wl_registry::WlRegistry: GlobalListContents, wl_compositor::WlCompositor: (), wl_surface::WlSurface: (),
        wl_shm::WlShm: (), wl_shm_pool::WlShmPool: (), wl_buffer::WlBuffer: (), xdg_toplevel::XdgToplevel: ());
impl Dispatch<wl_callback::WlCallback, ()> for Win {
    fn event(s: &mut Self, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        s.frame = true;
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Win {
    fn event(_: &mut Self, b: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            b.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for Win {
    fn event(s: &mut Self, x: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            x.ack_configure(serial);
            s.configured = true;
        }
    }
}

fn frames(secs: u64) -> Vec<f64> {
    const W: i32 = 320;
    const H: i32 = 200;
    let conn = Connection::connect_to_env().expect("connect to Evo");
    let (globals, mut queue) = registry_queue_init::<Win>(&conn).expect("registry");
    let qh = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 1..=4, ()).unwrap();
    let base: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=2, ()).unwrap();
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).unwrap();
    let surface = compositor.create_surface(&qh, ());
    let xdg = base.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_app_id("org.pyxis.stress".into());
    toplevel.set_title("stress".into());
    surface.commit();
    let mut win = Win::default();
    while !win.configured {
        queue.blocking_dispatch(&mut win).unwrap();
    }
    let len = (W * H * 4) as usize;
    let buffers: Vec<_> = [0xff34_4a5eu32, 0xff5e_4a34]
        .iter()
        .map(|c| {
            // SAFETY: memfd_create returns a fresh fd we own, or -1.
            let raw = unsafe { libc::memfd_create(c"stress".as_ptr(), libc::MFD_CLOEXEC) };
            assert!(raw >= 0);
            let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(raw) });
            std::io::Write::write_all(&mut &file, &c.to_le_bytes().repeat((W * H) as usize)).unwrap();
            let pool = shm.create_pool(file.as_fd(), len as i32, &qh, ());
            pool.create_buffer(0, W, H, W * 4, wl_shm::Format::Argb8888, &qh, ())
        })
        .collect();
    let end = Instant::now() + Duration::from_secs(secs);
    let (mut gaps, mut last, mut i) = (Vec::new(), None::<Instant>, 0);
    while Instant::now() < end {
        surface.frame(&qh, ());
        surface.attach(Some(&buffers[i % 2]), 0, 0);
        surface.damage_buffer(0, 0, W, H);
        surface.commit();
        win.frame = false;
        while !win.frame {
            queue.blocking_dispatch(&mut win).unwrap();
        }
        let now = Instant::now();
        // The first half second is the window opening.
        if i > 30 {
            gaps.push((now - last.unwrap()).as_secs_f64() * 1000.0);
        }
        last = Some(now);
        i += 1;
    }
    gaps
}

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let body = |s: Option<&&str>| s.map_or(json!({}), |s| serde_json::from_str(s).expect("JSON"));
    match a.as_slice() {
        ["bus", conns, secs, service, method, rest @ ..] => {
            let secs: u64 = secs.parse().unwrap();
            let tasks: Vec<_> = (0..conns.parse::<usize>().unwrap())
                .map(|_| tokio::spawn(calls(secs, None, service.to_string(), method.to_string(), body(rest.first()))))
                .collect();
            let (mut ms, mut errors) = (Vec::new(), 0);
            for t in tasks {
                let (m, e) = t.await.unwrap();
                ms.extend(m);
                errors += e;
            }
            report(&format!("bus x{conns} {service}.{method}"), ms, secs as f64, errors);
        }
        ["watch", secs, service, method, rest @ ..] => {
            let secs: u64 = secs.parse().unwrap();
            let (ms, e) = calls(secs, Some(Duration::from_millis(50)), service.to_string(), method.to_string(), body(rest.first())).await;
            report(&format!("watch {service}.{method}"), ms, secs as f64, e);
        }
        ["frames", secs] => {
            let secs: u64 = secs.parse().unwrap();
            // A window behind others gets one callback a second, on purpose.
            let (covered, seen): (Vec<_>, Vec<_>) = frames(secs).into_iter().partition(|ms| (990.0..1015.0).contains(ms));
            report(&format!("frames covered={}", covered.len()), seen, secs as f64, 0);
        }
        _ => {
            eprintln!("usage: stress bus CONNS SECS SERVICE METHOD [JSON] | watch SECS SERVICE METHOD [JSON] | frames SECS");
            std::process::exit(2);
        }
    }
}
