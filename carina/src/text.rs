//! The serial console renderer: the same screens, numbered, so a person on a
//! serial line and the test harness can drive the menu the screen shows.
//!
//! Every screen starts with a tag line, `[carina screen=<kind> title=...]`,
//! and results and exits have `[carina result=ok|failed]` and
//! `[carina exit=<what>]`, so a suite can `#!must` on them without matching
//! prose that will be reworded.
//!
//! Input is one line at a time. A menu or a list takes its number (`b` goes
//! back); a yes/no takes `y` or `n`; a typed phrase or a password takes the
//! text itself (`/back` leaves); a result or a log takes Enter.

use std::io::{self, Write};

use crate::machine::{Event, Exit, Kind, View};

/// The word that leaves a text prompt. Not `b`: that could be a password.
pub const BACK_WORD: &str = "/back";

pub fn kind_tag(kind: &Kind) -> &'static str {
    match kind {
        Kind::Menu { .. } => "menu",
        Kind::Choice { .. } => "choice",
        Kind::Confirm { .. } => "confirm",
        Kind::Typed { .. } => "typed",
        Kind::Secret { .. } => "secret",
        Kind::Busy { .. } => "busy",
        Kind::Done { .. } => "done",
        Kind::Log => "log",
    }
}

/// Draws one screen.
pub fn render(view: &View, out: &mut dyn Write) -> io::Result<()> {
    writeln!(out)?;
    writeln!(out, "[carina screen={} title={:?}]", kind_tag(&view.kind), view.title)?;
    writeln!(out, "=== {} ===", view.title)?;
    for l in &view.lines {
        writeln!(out, "{l}")?;
    }
    if let Some(e) = &view.error {
        writeln!(out, "! {e}")?;
    }
    match &view.kind {
        Kind::Menu { items } => {
            writeln!(out)?;
            for i in items {
                if i.hint.is_empty() {
                    writeln!(out, "  {}) {}", i.key, i.label)?;
                } else {
                    writeln!(out, "  {}) {}  -  {}", i.key, i.label, i.hint)?;
                }
            }
            write!(out, "Type a number and press Enter: ")?;
        }
        Kind::Choice { items } => {
            writeln!(out)?;
            for i in items {
                if i.hint.is_empty() {
                    writeln!(out, "  {}) {}", i.key, i.label)?;
                } else {
                    writeln!(out, "  {}) {}  ({})", i.key, i.label, i.hint)?;
                }
            }
            write!(out, "Type a number, or b to go back: ")?;
        }
        Kind::Confirm { yes, no, .. } => {
            writeln!(out)?;
            write!(out, "Type y for \"{yes}\" or n for \"{no}\": ")?;
        }
        Kind::Typed { .. } => {
            write!(out, "Type it here (or {BACK_WORD} to cancel): ")?;
        }
        Kind::Secret { label } => {
            write!(out, "{label} (or {BACK_WORD} to cancel): ")?;
        }
        Kind::Busy { .. } => {}
        Kind::Done { ok } => {
            writeln!(out, "[carina result={}]", if *ok { "ok" } else { "failed" })?;
            write!(out, "Press Enter to go back to the menu: ")?;
        }
        Kind::Log => {
            writeln!(out, "-- end of log --")?;
            write!(out, "Press Enter to go back: ")?;
        }
    }
    out.flush()
}

/// A line of progress for a long action.
pub fn render_progress(p: &crate::backend::Progress, out: &mut dyn Write) -> io::Result<()> {
    match p.fraction {
        Some(f) => writeln!(out, "[carina progress={:.0}] {}", (f * 100.0).clamp(0.0, 100.0), p.text),
        None => writeln!(out, "[carina progress=-] {}", p.text),
    }?;
    out.flush()
}

pub fn render_exit(e: Exit, out: &mut dyn Write) -> io::Result<()> {
    let what = match e {
        Exit::Reboot => "reboot",
        Exit::PowerOff => "poweroff",
        Exit::BootSlot => "bootslot",
        Exit::Shell => "shell",
    };
    writeln!(out, "[carina exit={what}]")?;
    out.flush()
}

/// What a typed line means on `view`'s screen, or `None` if it means nothing
/// there (the caller says so and asks again).
pub fn parse(view: &View, line: &str) -> Option<Event> {
    let t = line.trim();
    match &view.kind {
        Kind::Menu { items } => items.iter().position(|i| i.key == t).map(Event::Pick),
        Kind::Choice { items } => {
            if matches!(t.to_ascii_lowercase().as_str(), "b" | "back") {
                Some(Event::Back)
            } else {
                items.iter().position(|i| i.key == t).map(Event::Pick)
            }
        }
        Kind::Confirm { .. } => match t.to_ascii_lowercase().as_str() {
            "y" | "yes" => Some(Event::Yes),
            "n" | "no" | "b" | "back" => Some(Event::No),
            _ => None,
        },
        Kind::Typed { .. } | Kind::Secret { .. } => {
            if t == BACK_WORD {
                Some(Event::Back)
            } else {
                // The raw line, not the trimmed one: a password may have spaces.
                Some(Event::Submit(line.trim_end_matches(['\r', '\n']).to_string()))
            }
        }
        Kind::Done { .. } | Kind::Log => Some(Event::Continue),
        Kind::Busy { .. } => None,
    }
}

/// Reading lines from a console without fighting a shell for it.
///
/// A reader thread polls fd 0; while `pause()`d it does not touch it, so a
/// root shell run on the same console gets every keystroke. Secrets are read
/// with echo off when the console is a terminal.
pub mod console {
    use std::{
        io::{self, Read},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::Duration,
    };

    /// Shared between the reader and whoever runs the shell.
    #[derive(Default)]
    pub struct Gate {
        paused: AtomicBool,
        /// True while the reader is parked (not in the middle of a read).
        parked: AtomicBool,
    }

    impl Gate {
        pub fn new() -> Arc<Gate> {
            Arc::new(Gate::default())
        }

        /// Stops the reader using the console and waits until it has let go.
        pub fn pause(&self) {
            self.paused.store(true, Ordering::SeqCst);
            while !self.parked.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        pub fn resume(&self) {
            self.paused.store(false, Ordering::SeqCst);
        }
    }

    struct Termios(Option<libc::termios>);

    impl Termios {
        /// Turns echo off on stdin if it is a terminal.
        fn echo_off() -> Termios {
            // SAFETY: a zeroed termios is a valid out-parameter; tcgetattr
            // fills it, and we only use it if it returned 0.
            unsafe {
                let mut t: libc::termios = std::mem::zeroed();
                if libc::isatty(0) == 1 && libc::tcgetattr(0, &mut t) == 0 {
                    let saved = t;
                    t.c_lflag &= !libc::ECHO;
                    libc::tcsetattr(0, libc::TCSANOW, &t);
                    return Termios(Some(saved));
                }
            }
            Termios(None)
        }
    }

    impl Drop for Termios {
        fn drop(&mut self) {
            if let Some(t) = &self.0 {
                // SAFETY: restores what tcgetattr gave us.
                unsafe { libc::tcsetattr(0, libc::TCSANOW, t) };
            }
        }
    }

    /// Waits up to `ms` for fd 0 to have input. `Ok(true)` readable or hung up.
    fn wait_readable(ms: i32) -> io::Result<bool> {
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd, count 1.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        if n < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::Interrupted { Ok(false) } else { Err(e) };
        }
        Ok(n > 0)
    }

    /// Reads lines from stdin, calling `on_line(line)` for each until EOF or
    /// `on_line` returns false. `wants_secret()` is asked before each wait.
    pub fn read_lines(
        gate: &Gate,
        mut wants_secret: impl FnMut() -> bool,
        mut on_line: impl FnMut(String) -> bool,
    ) -> io::Result<()> {
        let mut pending: Vec<u8> = Vec::new();
        let mut stdin = io::stdin().lock();
        let mut echo_guard: Option<Termios> = None;
        loop {
            if gate.paused.load(Ordering::SeqCst) {
                echo_guard = None;
                gate.parked.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            gate.parked.store(false, Ordering::SeqCst);
            let secret = wants_secret();
            match (secret, echo_guard.is_some()) {
                (true, false) => echo_guard = Some(Termios::echo_off()),
                (false, true) => echo_guard = None,
                _ => {}
            }
            if !wait_readable(200)? {
                continue;
            }
            // Park again right away if a pause arrived while we waited: the
            // shell must not lose a keystroke to us.
            if gate.paused.load(Ordering::SeqCst) {
                continue;
            }
            let mut buf = [0u8; 256];
            let n = match stdin.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            pending.extend_from_slice(&buf[..n]);
            while let Some(at) = pending.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = pending.drain(..=at).collect();
                let line = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
                if !on_line(line) {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeBackend;
    use crate::machine::Machine;

    fn menu_view() -> View {
        Machine::new(FakeBackend::demo()).view()
    }

    fn text(view: &View) -> String {
        let mut out = Vec::new();
        render(view, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_menu_is_numbered_and_tagged() {
        let t = text(&menu_view());
        assert!(t.contains("[carina screen=menu title=\"Pyxis Recovery\"]"));
        assert!(t.contains("  1) Start another version"));
        assert!(t.contains("  8) Erase everything"));
        assert!(t.contains("  0) Turn off"));
    }

    #[test]
    fn numbers_pick_and_nonsense_means_nothing() {
        let v = menu_view();
        assert_eq!(parse(&v, "2"), Some(Event::Pick(1)));
        assert_eq!(parse(&v, " 0 "), Some(Event::Pick(9)));
        assert_eq!(parse(&v, "11"), None);
        assert_eq!(parse(&v, "erase"), None);
        assert_eq!(parse(&v, ""), None);
    }

    #[test]
    fn yes_no_and_back() {
        let v = View {
            title: "t".into(),
            lines: vec![],
            kind: Kind::Confirm { yes: "Go".into(), no: "Stop".into(), danger: true },
            error: None,
        };
        assert_eq!(parse(&v, "Y"), Some(Event::Yes));
        assert_eq!(parse(&v, "no"), Some(Event::No));
        assert_eq!(parse(&v, "b"), Some(Event::No));
        assert_eq!(parse(&v, "maybe"), None);
    }

    #[test]
    fn the_passphrase_prompt_is_tagged_secret_and_names_what_it_is_for() {
        let mut m = Machine::new(FakeBackend::demo());
        m.backend_mut().lock_data("pw");
        m.handle(Event::Pick(crate::machine::MENU_FSCK), &mut |_| {});
        let v = m.view();
        let t = text(&v);
        assert!(t.contains("[carina screen=secret title=\"Your files are locked\""), "{t}");
        assert!(t.contains("Passphrase (or"), "{t}");
        // What the user types goes through untrimmed, like any secret.
        assert_eq!(parse(&v, "pass phrase \n"), Some(Event::Submit("pass phrase ".into())));
    }

    #[test]
    fn typed_text_goes_through_untrimmed_except_the_newline_and_back_leaves() {
        let v = View {
            title: "t".into(),
            lines: vec![],
            kind: Kind::Secret { label: "Password".into() },
            error: None,
        };
        assert_eq!(parse(&v, " pa ss \r\n"), Some(Event::Submit(" pa ss ".into())));
        assert_eq!(parse(&v, "b"), Some(Event::Submit("b".into())));
        assert_eq!(parse(&v, "/back"), Some(Event::Back));
    }

    #[test]
    fn a_result_shows_ok_or_failed_for_the_harness() {
        let v = View { title: "x".into(), lines: vec!["l".into()], kind: Kind::Done { ok: false }, error: None };
        assert!(text(&v).contains("[carina result=failed]"));
        let v = View { kind: Kind::Done { ok: true }, ..v };
        assert!(text(&v).contains("[carina result=ok]"));
    }

    #[test]
    fn an_error_is_marked_above_the_prompt() {
        let v = View {
            title: "t".into(),
            lines: vec![],
            kind: Kind::Secret { label: "Password".into() },
            error: Some("That is not the password. 4 tries left.".into()),
        };
        let t = text(&v);
        let err = t.find("! That is not").unwrap();
        let prompt = t.find("Password (or").unwrap();
        assert!(err < prompt);
    }

    #[test]
    fn progress_lines_carry_a_percentage_when_there_is_one() {
        let mut out = Vec::new();
        render_progress(&crate::backend::Progress::new("Copying", Some(0.5)), &mut out).unwrap();
        render_progress(&crate::backend::Progress::new("Working", None), &mut out).unwrap();
        let t = String::from_utf8(out).unwrap();
        assert!(t.contains("[carina progress=50] Copying"));
        assert!(t.contains("[carina progress=-] Working"));
    }
}
