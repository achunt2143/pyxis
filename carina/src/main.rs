//! `pyxis-carina`: Pyxis Recovery's program.
//!
//! ```text
//! pyxis-carina [--fake] [--text] [--ui] [--shell=serial|screen]
//! ```
//!
//! With no flags it runs the screen if this build has one and a display is
//! there, and always the serial text mirror; with `--text` only the mirror.
//! `--fake` swaps the real backend for the scripted one, to try the menu on a
//! machine that has no Pyxis disk. Both renderers drive one machine.
//!
//! The root shell needs a console of its own. With only `--text` it runs right
//! there. With `--ui`, the screen holds the display, so by default the shell
//! is left to the launcher (exit code 42); `--shell=serial` (with `--text`)
//! runs it on the serial console instead, which is what the test harness has.
//!
//! Exit codes (the launcher, `mkosi/recovery/.../pyxis-carina-launch`, reads
//! them): 0 the machine is going down (reboot, power off or booting another
//! slot), 42 the user asked for a root shell on the screen's console (the
//! launcher runs it there, then starts this again).

use std::{
    io::{self, Write},
    process::ExitCode,
    sync::{Arc, Mutex},
};

use carina::{
    backend::{Backend, ShellEnd},
    fake::FakeBackend,
    hub::{Hub, Input, Sink, Update},
    machine::{Exit, Kind, Machine, View},
    real::{self, Config, RealBackend},
    text::{self, console},
};

/// What the launcher sees when the screen asked for a shell (`Exit::Shell`).
const EXIT_SHELL: u8 = 42;

struct Args {
    fake: bool,
    text: bool,
    ui: bool,
    shell_on_serial: bool,
}

fn parse_args() -> Result<Args, String> {
    let (mut fake, mut text, mut ui, mut shell_on_serial) = (false, false, false, false);
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--fake" => fake = true,
            "--text" => text = true,
            "--ui" => ui = true,
            "--shell=serial" => shell_on_serial = true,
            "--shell=screen" => shell_on_serial = false,
            "-h" | "--help" => {
                println!("usage: pyxis-carina [--fake] [--text] [--ui] [--shell=serial|screen]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if !text && !ui {
        // Default: both where the build has a screen, else the mirror.
        text = true;
        ui = cfg!(feature = "ui") && std::env::var_os("CARINA_NO_UI").is_none();
    }
    #[cfg(not(feature = "ui"))]
    if ui {
        return Err("this build has no screen (build with --features kms or ui)".into());
    }
    if shell_on_serial && !text {
        return Err("--shell=serial needs --text".into());
    }
    Ok(Args { fake, text, ui, shell_on_serial })
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pyxis-carina: {e}");
            return ExitCode::from(2);
        }
    };
    if args.fake {
        run(args, FakeBackend::demo(), None)
    } else {
        let mut backend = RealBackend::new(Config::system());
        let gate = text::console::Gate::new();
        if args.ui && !args.shell_on_serial {
            // The screen holds the display: a shell can't share it, so ask
            // the launcher to run one on the console and come back.
            backend.set_shell(Box::new(|| Ok(ShellEnd::HandedToLauncher)));
        } else {
            let g = gate.clone();
            backend.set_shell(Box::new(move || {
                g.pause();
                let r = real::bash_shell();
                g.resume();
                r
            }));
        }
        run(args, backend, Some(gate))
    }
}

fn run<B: Backend + Send + 'static>(args: Args, backend: B, gate: Option<Arc<console::Gate>>) -> ExitCode {
    let machine = Machine::new(backend);
    let current: Arc<Mutex<Option<View>>> = Arc::new(Mutex::new(None));
    let mut sinks: Vec<Sink> = Vec::new();

    if args.text {
        let cur = current.clone();
        sinks.push(Box::new(move |u| {
            let mut out = io::stdout().lock();
            let _ = match u {
                Update::View(v) => {
                    *cur.lock().unwrap() = Some(v.clone());
                    // A busy screen is drawn by its progress lines.
                    if matches!(v.kind, Kind::Busy { .. }) {
                        Ok(())
                    } else {
                        text::render(v, &mut out)
                    }
                }
                Update::Progress(p) => text::render_progress(p, &mut out),
                Update::Rejected => writeln!(out, "That is not one of the choices."),
                Update::Exit(e) => text::render_exit(*e, &mut out),
            };
        }));
    }

    #[cfg(feature = "ui")]
    let ui_handle = if args.ui { Some(carina::ui::sink()) } else { None };
    #[cfg(feature = "ui")]
    if let Some(h) = &ui_handle {
        sinks.push(h.make_sink());
    }

    let hub = Hub::start(machine, sinks);

    // The serial console feeds raw lines in from its own thread; the machine
    // decodes each against the screen it lands on.
    if args.text {
        let tx = hub.events.clone();
        let cur = current.clone();
        let gate = gate.unwrap_or_else(console::Gate::new);
        std::thread::spawn(move || {
            let _ = console::read_lines(
                &gate,
                move || matches!(cur.lock().unwrap().as_ref().map(|v| &v.kind), Some(Kind::Secret { .. })),
                move |line| tx.send(Input::Line(line)).is_ok(),
            );
        });
    }

    #[cfg(feature = "ui")]
    if let Some(h) = ui_handle {
        // The window runs on this thread until the machine exits.
        h.run(hub.events.clone());
    }

    let (_machine, exit) = hub.join();
    ExitCode::from(if exit == Some(Exit::Shell) { EXIT_SHELL } else { 0 })
}
