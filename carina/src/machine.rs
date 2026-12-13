//! The menu as a state machine.
//!
//! One `Machine` owns a `Backend` and answers two questions: what is on the
//! screen (`view`), and what happens when the user does something
//! (`handle`). Both renderers, the Slint window and the numbered serial
//! console, are thin: they draw a `View` and turn input into `Event`s. All
//! the rules live here, once, so the harness drives the same logic the user's
//! eyes do.
//!
//! Rules this file keeps (plan §6):
//! - **Erase everything** asks for a typed phrase and nothing else: no
//!   password (the point is that someone who forgot it can still start over).
//! - **The root shell** asks for the session user's password unless this is a
//!   dev image, and refuses an account that has none.
//! - **A destructive action never runs on a stray key**: reset asks yes/no,
//!   reinstall names the version, erase wants the phrase.
//! - **Files behind a passphrase** ask for it first; nothing but erase works
//!   on a locked volume.

use std::fmt;

use crate::backend::{
    human_size, AuthMode, Backend, DataState, Error, InstallImage, LogSource, PasswordCheck,
    Progress, Report, ShellEnd, Slot, Summary, UsbDevice,
};

/// What the user types to confirm an erase. Exact, lower case, after
/// trimming: this is meant to be deliberate.
pub const ERASE_PHRASE: &str = "erase everything";

/// How many log lines a screen asks the backend for.
pub const LOG_LINES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    /// What the serial console accepts: `1`..`9`, `0`.
    pub key: String,
    pub label: String,
    pub hint: String,
    /// Drawn in the spinner's red.
    pub danger: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The main menu.
    Menu { items: Vec<MenuItem> },
    /// A list to pick from, with a way back.
    Choice { items: Vec<MenuItem> },
    Confirm { yes: String, no: String, danger: bool },
    /// Type `phrase` exactly to go on.
    Typed { phrase: String },
    /// A password or passphrase: drawn as dots, never echoed.
    Secret { label: String },
    Busy { fraction: Option<f32> },
    /// The outcome of something. Continue goes back to the menu.
    Done { ok: bool },
    /// Scrollable text.
    Log,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    /// Body text, one paragraph or line per entry (the log's lines for `Log`).
    pub lines: Vec<String>,
    pub kind: Kind,
    /// A refusal to show above the prompt (wrong password and the like).
    pub error: Option<String>,
}

impl View {
    pub fn busy(p: &Progress) -> View {
        View {
            title: "Working".into(),
            lines: vec![p.text.clone()],
            kind: Kind::Busy { fraction: p.fraction },
            error: None,
        }
    }
}

/// What the user can do. The serial console maps lines to these.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    /// Pick entry `n` (0-based) of a `Menu` or `Choice`.
    Pick(usize),
    Yes,
    No,
    /// Text for a `Typed` or `Secret` screen.
    Submit(String),
    Back,
    /// Dismiss a `Done`.
    Continue,
}

// Passwords travel in `Submit`: never print them.
impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Pick(n) => write!(f, "Pick({n})"),
            Event::Yes => f.write_str("Yes"),
            Event::No => f.write_str("No"),
            Event::Submit(s) => write!(f, "Submit(<{} chars>)", s.chars().count()),
            Event::Back => f.write_str("Back"),
            Event::Continue => f.write_str("Continue"),
        }
    }
}

/// Why the program should stop looping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Reboot,
    PowerOff,
    /// Another version was set to start once, and the machine is rebooting.
    BootSlot,
    /// The screen's launcher is to run a root shell, then start us again.
    Shell,
}

/// What a screen was asked for before it had to ask for a passphrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Needs {
    Reset,
    Fsck,
    CopyFiles,
    Logs(LogSource),
    Shell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UsbPurpose {
    Copy,
    Reinstall,
}

#[derive(Clone, Debug)]
enum State {
    Menu,
    PickSlot { slots: Vec<Slot> },
    Unlock { then: Needs, error: Option<String> },
    ConfirmReset,
    TypeErase { error: Option<String> },
    PickUsb { purpose: UsbPurpose, devices: Vec<UsbDevice> },
    ConfirmReinstall { device: UsbDevice, image: InstallImage },
    PickLog,
    Log { source: LogSource, lines: Vec<String> },
    Password { user: String, error: Option<String> },
    Done { ok: bool, title: String, lines: Vec<String> },
    Exited(Exit),
}

pub struct Machine<B: Backend> {
    backend: B,
    state: State,
}

/// The menu, in the order the console numbers it.
fn menu_items() -> Vec<MenuItem> {
    let item = |key: &str, label: &str, hint: &str, danger: bool| MenuItem {
        key: key.into(),
        label: label.into(),
        hint: hint.into(),
        danger,
    };
    vec![
        item("1", "Start another version", "Use a different copy of Pyxis, once", false),
        item("2", "Reset Pyxis, keep my files", "Fix a system that will not behave", false),
        item("3", "Check and repair my files", "Look for damage on your files' disk", false),
        item("4", "Copy my files to a USB drive", "Make a backup before anything else", false),
        item("5", "Reinstall Pyxis from a USB drive", "Replaces the system, keeps your files", false),
        item("6", "Read the logs", "See why Pyxis did not start", false),
        item("7", "Open a command line", "For experts; asks for your password", false),
        item("8", "Erase everything", "Starts over with an empty disk", true),
        item("9", "Restart", "", false),
        item("0", "Turn off", "", false),
    ]
}

const MENU_BOOT: usize = 0;
const MENU_RESET: usize = 1;
pub(crate) const MENU_FSCK: usize = 2;
const MENU_COPY: usize = 3;
const MENU_REINSTALL: usize = 4;
const MENU_LOGS: usize = 5;
const MENU_SHELL: usize = 6;
const MENU_ERASE: usize = 7;
const MENU_RESTART: usize = 8;
const MENU_OFF: usize = 9;

fn choice(items: impl IntoIterator<Item = (String, String)>) -> Vec<MenuItem> {
    items
        .into_iter()
        .enumerate()
        .map(|(i, (label, hint))| MenuItem { key: (i + 1).to_string(), label, hint, danger: false })
        .collect()
}

impl<B: Backend> Machine<B> {
    pub fn new(backend: B) -> Self {
        Machine { backend, state: State::Menu }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn into_backend(self) -> B {
        self.backend
    }

    /// `Some` once the machine is going down; drivers stop then.
    pub fn exit(&self) -> Option<Exit> {
        match self.state {
            State::Exited(e) => Some(e),
            _ => None,
        }
    }

    pub fn view(&self) -> View {
        let plain = |title: &str, lines: Vec<String>, kind: Kind| View {
            title: title.into(),
            lines,
            kind,
            error: None,
        };
        match &self.state {
            State::Menu => plain(
                "Pyxis Recovery",
                vec!["Something went wrong, or you asked to be here. Pick what to try.".into()],
                Kind::Menu { items: menu_items() },
            ),
            State::PickSlot { slots } => plain(
                "Start another version",
                vec!["Pick a copy of Pyxis to start once. The next restart goes back to normal.".into()],
                Kind::Choice {
                    items: choice(slots.iter().map(|s| (s.describe(), String::new()))),
                },
            ),
            State::Unlock { error, .. } => View {
                title: "Your files are locked".into(),
                lines: vec!["Type the passphrase you chose for this computer.".into()],
                kind: Kind::Secret { label: "Passphrase".into() },
                error: error.clone(),
            },
            State::ConfirmReset => plain(
                "Reset Pyxis?",
                vec![
                    "This puts Pyxis back to how it was when it was installed: your accounts and passwords, settings and installed apps are removed.".into(),
                    "Your files and your apps' data stay where they are. You will set Pyxis up again on the next start.".into(),
                ],
                Kind::Confirm { yes: "Reset Pyxis".into(), no: "Cancel".into(), danger: true },
            ),
            State::TypeErase { error } => View {
                title: "Erase everything?".into(),
                lines: vec![
                    "This deletes all your files, accounts, settings and apps for good. It cannot be undone.".into(),
                    format!("To go on, type: {ERASE_PHRASE}"),
                ],
                kind: Kind::Typed { phrase: ERASE_PHRASE.into() },
                error: error.clone(),
            },
            State::PickUsb { purpose, devices } => plain(
                match purpose {
                    UsbPurpose::Copy => "Copy my files",
                    UsbPurpose::Reinstall => "Reinstall Pyxis",
                },
                vec![match purpose {
                    UsbPurpose::Copy => "Pick the drive to copy your files to.".into(),
                    UsbPurpose::Reinstall => "Pick the drive with the Pyxis install files on it.".into(),
                }],
                Kind::Choice {
                    items: choice(devices.iter().map(|d| (d.describe(), d.path.clone()))),
                },
            ),
            State::ConfirmReinstall { device, image } => plain(
                "Reinstall Pyxis?",
                vec![
                    format!(
                        "Install Pyxis {} ({}) from {}.",
                        image.version,
                        human_size(image.size_bytes),
                        device.name
                    ),
                    "It replaces the copy of Pyxis that did not start properly. Your files stay.".into(),
                ],
                Kind::Confirm { yes: "Reinstall".into(), no: "Cancel".into(), danger: false },
            ),
            State::PickLog => plain(
                "Read the logs",
                vec!["Which log do you want to read?".into()],
                Kind::Choice {
                    items: choice(
                        [LogSource::LastBoot, LogSource::PreviousBoot, LogSource::Recovery]
                            .map(|s| (s.label().to_string(), String::new())),
                    ),
                },
            ),
            State::Log { source, lines } => View {
                title: source.label().into(),
                lines: lines.clone(),
                kind: Kind::Log,
                error: None,
            },
            State::Password { user, error } => View {
                title: "Open a command line".into(),
                lines: vec![format!("This gives full control of the computer. Type {user}'s password.")],
                kind: Kind::Secret { label: "Password".into() },
                error: error.clone(),
            },
            State::Done { ok, title, lines } => {
                plain(title, lines.clone(), Kind::Done { ok: *ok })
            }
            State::Exited(e) => plain(
                match e {
                    Exit::Reboot => "Restarting",
                    Exit::PowerOff => "Turning off",
                    Exit::BootSlot => "Starting the other version",
                    Exit::Shell => "Opening a command line",
                },
                vec![],
                Kind::Busy { fraction: None },
            ),
        }
    }

    /// Applies one event. Events that mean nothing on the current screen are
    /// ignored, so a stray key does nothing. Long actions call `progress`.
    pub fn handle(&mut self, event: Event, progress: Report) {
        let state = std::mem::replace(&mut self.state, State::Menu);
        self.state = match (state, event) {
            (s @ State::Exited(_), _) => s,

            (State::Menu, Event::Pick(i)) => self.pick_menu(i, progress),
            (State::Menu, _) => State::Menu,

            (State::PickSlot { slots }, Event::Pick(i)) => match slots.get(i) {
                Some(slot) => self.boot_other(slot.clone()),
                None => State::PickSlot { slots },
            },
            (State::PickSlot { .. }, Event::Back) => State::Menu,

            (State::Unlock { then, .. }, Event::Submit(pass)) => match self.backend.unlock_data(&pass) {
                Ok(()) => self.begin(then, progress),
                Err(e) => State::Unlock { then, error: Some(e.message().to_string()) },
            },
            (State::Unlock { .. }, Event::Back) => State::Menu,

            (State::ConfirmReset, Event::Yes) => self.run_reset(progress),
            (State::ConfirmReset, Event::No | Event::Back) => State::Menu,

            (State::TypeErase { .. }, Event::Submit(text)) => {
                if text.trim() == ERASE_PHRASE {
                    self.run_erase(progress)
                } else {
                    State::TypeErase {
                        error: Some(format!("That is not the phrase. Type exactly: {ERASE_PHRASE}")),
                    }
                }
            }
            (State::TypeErase { .. }, Event::Back) => State::Menu,

            (State::PickUsb { purpose, devices }, Event::Pick(i)) => match devices.get(i).cloned() {
                Some(dev) => self.usb_picked(purpose, dev, progress),
                None => State::PickUsb { purpose, devices },
            },
            (State::PickUsb { .. }, Event::Back) => State::Menu,

            (State::ConfirmReinstall { device, .. }, Event::Yes) => self.run_reinstall(device, progress),
            (State::ConfirmReinstall { .. }, Event::No | Event::Back) => State::Menu,

            (State::PickLog, Event::Pick(i)) => {
                match [LogSource::LastBoot, LogSource::PreviousBoot, LogSource::Recovery].get(i) {
                    Some(&src) => self.begin(Needs::Logs(src), progress),
                    None => State::PickLog,
                }
            }
            (State::PickLog, Event::Back) => State::Menu,

            (State::Log { .. }, Event::Back | Event::Continue) => State::PickLog,

            (State::Password { user, .. }, Event::Submit(pass)) => self.check_shell_password(user, pass),
            (State::Password { .. }, Event::Back) => State::Menu,

            (State::Done { .. }, Event::Continue | Event::Back) => State::Menu,

            // Anything else (a number on a Done screen, Yes on a menu): no-op.
            (s, _) => s,
        };
    }

    // ---- menu --------------------------------------------------------

    fn pick_menu(&mut self, i: usize, progress: Report) -> State {
        match i {
            MENU_BOOT => match self.backend.slots() {
                Ok(slots) if slots.is_empty() => failed("Start another version", &Error::failed("No copy of Pyxis was found on this computer.")),
                Ok(slots) => State::PickSlot { slots },
                Err(e) => failed("Start another version", &e),
            },
            MENU_RESET => self.begin(Needs::Reset, progress),
            MENU_FSCK => self.begin(Needs::Fsck, progress),
            MENU_COPY => self.begin(Needs::CopyFiles, progress),
            MENU_REINSTALL => self.list_usb(UsbPurpose::Reinstall),
            MENU_LOGS => State::PickLog,
            MENU_SHELL => self.begin(Needs::Shell, progress),
            MENU_ERASE => State::TypeErase { error: None },
            MENU_RESTART => match self.backend.reboot() {
                Ok(()) => State::Exited(Exit::Reboot),
                Err(e) => failed("Restart", &e),
            },
            MENU_OFF => match self.backend.power_off() {
                Ok(()) => State::Exited(Exit::PowerOff),
                Err(e) => failed("Turn off", &e),
            },
            _ => State::Menu,
        }
    }

    /// Starts something that needs the user's files open, asking for the
    /// passphrase first if they are locked.
    fn begin(&mut self, needs: Needs, progress: Report) -> State {
        // The recovery session's own log needs no files.
        if needs == Needs::Logs(LogSource::Recovery) {
            return self.show_log(LogSource::Recovery);
        }
        if needs == Needs::Shell {
            return self.start_shell();
        }
        let title = match needs {
            Needs::Shell => unreachable!("handled above"),
            Needs::Reset => "Reset Pyxis",
            Needs::Fsck => "Check my files",
            Needs::CopyFiles => "Copy my files",
            Needs::Logs(_) => "Read the logs",
        };
        match self.backend.data_state() {
            Ok(DataState::Open) => match needs {
                Needs::Reset => State::ConfirmReset,
                Needs::Fsck => self.run_fsck(progress),
                Needs::CopyFiles => self.list_usb(UsbPurpose::Copy),
                Needs::Logs(src) => self.show_log(src),
                Needs::Shell => unreachable!("handled above"),
            },
            Ok(DataState::Locked) => State::Unlock { then: needs, error: None },
            Ok(DataState::Missing) => failed(
                title,
                &Error::failed("No disk with your files on it was found."),
            ),
            Err(e) => failed(title, &e),
        }
    }

    // ---- actions -----------------------------------------------------

    fn boot_other(&mut self, slot: Slot) -> State {
        match self.backend.boot_slot(&slot.entry_id) {
            Ok(()) => State::Exited(Exit::BootSlot),
            Err(e) => failed("Start another version", &e),
        }
    }

    fn run_reset(&mut self, progress: Report) -> State {
        progress(Progress::new("Resetting Pyxis", None));
        match self.backend.reset_keep_files(progress) {
            Ok(Summary { mut lines }) => {
                lines.push("Restart to set Pyxis up again.".into());
                State::Done { ok: true, title: "Pyxis was reset".into(), lines }
            }
            Err(e) => failed("Reset Pyxis", &e),
        }
    }

    fn run_erase(&mut self, progress: Report) -> State {
        progress(Progress::new("Erasing everything", None));
        match self.backend.erase_everything(progress) {
            Ok(Summary { mut lines }) => {
                lines.push("Restart to set Pyxis up from scratch.".into());
                State::Done { ok: true, title: "Everything was erased".into(), lines }
            }
            Err(e) => failed("Erase everything", &e),
        }
    }

    fn run_fsck(&mut self, progress: Report) -> State {
        use crate::backend::FsckOutcome::*;
        progress(Progress::new("Checking your files' disk", None));
        match self.backend.fsck_data(progress) {
            Ok(r) => {
                let (ok, title) = match r.outcome {
                    Clean => (true, "No problems found"),
                    Repaired => (true, "Problems were found and repaired"),
                    Damaged => (false, "Some problems could not be repaired"),
                };
                let lines = if r.detail.is_empty() { vec![] } else { vec![r.detail] };
                State::Done { ok, title: title.into(), lines }
            }
            Err(e) => failed("Check my files", &e),
        }
    }

    fn list_usb(&mut self, purpose: UsbPurpose) -> State {
        let title = match purpose {
            UsbPurpose::Copy => "Copy my files",
            UsbPurpose::Reinstall => "Reinstall Pyxis",
        };
        match self.backend.usb_devices() {
            Ok(devices) if devices.is_empty() => failed(
                title,
                &Error::refused("No USB drive was found. Plug one in and try again."),
            ),
            Ok(devices) => State::PickUsb { purpose, devices },
            Err(e) => failed(title, &e),
        }
    }

    fn usb_picked(&mut self, purpose: UsbPurpose, dev: UsbDevice, progress: Report) -> State {
        match purpose {
            UsbPurpose::Copy => {
                progress(Progress::new(format!("Copying your files to {}", dev.name), None));
                match self.backend.copy_files_to_usb(&dev, progress) {
                    Ok(Summary { lines }) => State::Done {
                        ok: true,
                        title: "Your files were copied".into(),
                        lines,
                    },
                    Err(e) => failed("Copy my files", &e),
                }
            }
            UsbPurpose::Reinstall => match self.backend.find_install_image(&dev) {
                Ok(image) => State::ConfirmReinstall { device: dev, image },
                Err(e) => failed("Reinstall Pyxis", &e),
            },
        }
    }

    fn run_reinstall(&mut self, dev: UsbDevice, progress: Report) -> State {
        progress(Progress::new("Reinstalling Pyxis", None));
        match self.backend.reinstall_from_usb(&dev, progress) {
            Ok(Summary { mut lines }) => {
                lines.push("Restart to start the new copy of Pyxis.".into());
                State::Done { ok: true, title: "Pyxis was reinstalled".into(), lines }
            }
            Err(e) => failed("Reinstall Pyxis", &e),
        }
    }

    fn show_log(&mut self, source: LogSource) -> State {
        match self.backend.boot_logs(source, LOG_LINES) {
            Ok(lines) if lines.is_empty() => State::Done {
                ok: false,
                title: source.label().into(),
                lines: vec!["There is nothing in this log.".into()],
            },
            Ok(lines) => State::Log { source, lines },
            Err(e) => failed("Read the logs", &e),
        }
    }

    fn check_shell_password(&mut self, user: String, pass: String) -> State {
        match self.backend.check_password(&pass) {
            Ok(PasswordCheck::Granted) => self.run_shell(),
            Ok(PasswordCheck::Wrong { attempts_left }) => State::Password {
                user,
                error: Some(format!(
                    "That is not the password. {attempts_left} {} left.",
                    if attempts_left == 1 { "try" } else { "tries" }
                )),
            },
            Ok(PasswordCheck::Wait { seconds }) => State::Password {
                user,
                error: Some(format!("Too many wrong tries. Wait {seconds} seconds and try again.")),
            },
            Err(e) => failed("Open a command line", &e),
        }
    }

    /// The root shell's gate: nothing on a dev image, else the user's
    /// password, which lives on the files, so a locked disk is unlocked first.
    fn start_shell(&mut self) -> State {
        const TITLE: &str = "Open a command line";
        match self.backend.auth_mode() {
            Ok(AuthMode::Dev) => self.run_shell(),
            Ok(AuthMode::Locked) => State::Unlock { then: Needs::Shell, error: None },
            Ok(AuthMode::Password { user }) => State::Password { user, error: None },
            Ok(AuthMode::NoPassword { user }) => State::Done {
                ok: false,
                title: TITLE.into(),
                lines: vec![format!(
                    "{user} has no password, so there is nothing to check. Start Pyxis normally and set one in Settings, under Users & Lock."
                )],
            },
            Err(e) => failed(TITLE, &e),
        }
    }

    /// Runs the shell (blocking), then back to the menu.
    fn run_shell(&mut self) -> State {
        match self.backend.root_shell() {
            Ok(ShellEnd::Returned) => State::Menu,
            Ok(ShellEnd::HandedToLauncher) => State::Exited(Exit::Shell),
            Err(e) => failed("Open a command line", &e),
        }
    }
}

/// The screen for an action that did not happen.
fn failed(title: &str, e: &Error) -> State {
    let heading = match e {
        Error::Refused(_) => title.to_string(),
        Error::Failed(_) => format!("{title}: that did not work"),
    };
    State::Done { ok: false, title: heading, lines: vec![e.message().to_string()] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::FsckOutcome;
    use crate::fake::{Call, FakeBackend};

    fn machine() -> Machine<FakeBackend> {
        Machine::new(FakeBackend::demo())
    }

    fn step(m: &mut Machine<FakeBackend>, e: Event) {
        m.handle(e, &mut |_| {});
    }

    fn pick(m: &mut Machine<FakeBackend>, i: usize) {
        step(m, Event::Pick(i));
    }

    fn submit(m: &mut Machine<FakeBackend>, s: &str) {
        step(m, Event::Submit(s.into()));
    }

    fn done_title(m: &Machine<FakeBackend>) -> (bool, String) {
        let v = m.view();
        match v.kind {
            Kind::Done { ok } => (ok, v.title),
            other => panic!("expected a Done screen, got {other:?} ({})", v.title),
        }
    }

    fn at_menu(m: &Machine<FakeBackend>) -> bool {
        matches!(m.view().kind, Kind::Menu { .. })
    }

    #[test]
    fn the_menu_is_numbered_in_the_order_the_console_reads() {
        let m = machine();
        let Kind::Menu { items } = m.view().kind else { panic!() };
        let keys: Vec<_> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]);
        assert!(items[MENU_ERASE].danger && items.iter().filter(|i| i.danger).count() == 1);
        assert_eq!(items[MENU_ERASE].label, "Erase everything");
    }

    #[test]
    fn another_version_boots_the_slot_that_was_picked_and_exits() {
        let mut m = machine();
        pick(&mut m, MENU_BOOT);
        let Kind::Choice { items } = m.view().kind else { panic!() };
        assert_eq!(items.len(), 2);
        pick(&mut m, 1);
        assert_eq!(m.exit(), Some(Exit::BootSlot));
        let other = m.backend().slots.get(1).unwrap().entry_id.clone();
        assert!(m.backend().calls.contains(&Call::BootSlot(other)));
    }

    #[test]
    fn a_failed_boot_says_so_and_goes_back_to_the_menu() {
        let mut m = machine();
        m.backend_mut().fail("boot_slot", Error::failed("bootctl: no EFI variables"));
        pick(&mut m, MENU_BOOT);
        pick(&mut m, 0);
        assert_eq!(m.exit(), None);
        let (ok, title) = done_title(&m);
        assert!(!ok && title.contains("did not work"));
        assert_eq!(m.view().lines, ["bootctl: no EFI variables"]);
        step(&mut m, Event::Continue);
        assert!(at_menu(&m));
    }

    #[test]
    fn no_slots_is_a_message_not_an_empty_list() {
        let mut m = machine();
        m.backend_mut().slots.clear();
        pick(&mut m, MENU_BOOT);
        assert!(!done_title(&m).0);
    }

    #[test]
    fn reset_asks_first_and_only_runs_on_yes() {
        let mut m = machine();
        pick(&mut m, MENU_RESET);
        assert!(matches!(m.view().kind, Kind::Confirm { danger: true, .. }));
        assert!(!m.backend().calls.contains(&Call::Reset));
        step(&mut m, Event::No);
        assert!(at_menu(&m));
        assert!(!m.backend().calls.contains(&Call::Reset));

        pick(&mut m, MENU_RESET);
        step(&mut m, Event::Yes);
        assert!(m.backend().calls.contains(&Call::Reset));
        let (ok, title) = done_title(&m);
        assert!(ok && title == "Pyxis was reset");
    }

    #[test]
    fn a_stray_key_on_the_confirm_screen_does_nothing() {
        let mut m = machine();
        pick(&mut m, MENU_RESET);
        let before = m.view();
        pick(&mut m, 0);
        submit(&mut m, "y");
        assert_eq!(m.view(), before);
        assert!(!m.backend().calls.contains(&Call::Reset));
    }

    #[test]
    fn reset_on_a_locked_disk_asks_for_the_passphrase_then_confirms() {
        let mut m = machine();
        m.backend_mut().lock_data("correct horse");
        pick(&mut m, MENU_RESET);
        assert!(matches!(m.view().kind, Kind::Secret { .. }));

        submit(&mut m, "wrong");
        assert!(matches!(m.view().kind, Kind::Secret { .. }));
        assert!(m.view().error.is_some());
        assert!(!m.backend().calls.contains(&Call::Reset));

        submit(&mut m, "correct horse");
        assert!(matches!(m.view().kind, Kind::Confirm { .. }));
        step(&mut m, Event::Yes);
        assert!(done_title(&m).0);
    }

    #[test]
    fn fsck_on_a_locked_disk_unlocks_first_then_checks() {
        let mut m = machine();
        m.backend_mut().lock_data("correct horse");
        pick(&mut m, MENU_FSCK);
        assert!(matches!(m.view().kind, Kind::Secret { .. }));
        assert!(!m.backend().calls.contains(&Call::Fsck));

        submit(&mut m, "correct horse");
        let calls = &m.backend().calls;
        let unlock = calls.iter().position(|c| *c == Call::UnlockData).unwrap();
        let fsck = calls.iter().position(|c| *c == Call::Fsck).unwrap();
        assert!(unlock < fsck);
        assert!(done_title(&m).0);
    }

    #[test]
    fn copying_files_on_a_locked_disk_unlocks_first_then_lists_the_drives() {
        let mut m = machine();
        m.backend_mut().lock_data("pw");
        pick(&mut m, MENU_COPY);
        assert!(matches!(m.view().kind, Kind::Secret { .. }));
        submit(&mut m, "nope");
        assert!(m.view().error.is_some());
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::CopyFiles(_))));
        submit(&mut m, "pw");
        assert!(matches!(m.view().kind, Kind::Choice { .. }), "{:?}", m.view().kind);
    }

    #[test]
    fn backing_out_of_the_passphrase_returns_to_the_menu() {
        let mut m = machine();
        m.backend_mut().lock_data("pw");
        pick(&mut m, MENU_FSCK);
        step(&mut m, Event::Back);
        assert!(at_menu(&m));
        assert!(!m.backend().calls.contains(&Call::Fsck));
    }

    #[test]
    fn with_no_files_disk_the_actions_that_need_it_say_so() {
        for item in [MENU_RESET, MENU_FSCK, MENU_COPY] {
            let mut m = machine();
            m.backend_mut().data = DataState::Missing;
            pick(&mut m, item);
            let (ok, _) = done_title(&m);
            assert!(!ok, "menu item {item}");
        }
    }

    #[test]
    fn erase_refuses_the_wrong_phrase_and_never_calls_the_backend() {
        let mut m = machine();
        pick(&mut m, MENU_ERASE);
        assert!(matches!(m.view().kind, Kind::Typed { .. }));
        for wrong in ["", "yes", "erase", "ERASE EVERYTHING", "erase everythin", "erase everything now"] {
            submit(&mut m, wrong);
            assert!(matches!(m.view().kind, Kind::Typed { .. }), "{wrong:?}");
            assert!(m.view().error.is_some(), "{wrong:?}");
        }
        assert!(!m.backend().calls.contains(&Call::Erase));
    }

    #[test]
    fn erase_with_the_right_phrase_needs_no_password_and_no_unlock() {
        let mut m = machine();
        m.backend_mut().lock_data("pw");
        pick(&mut m, MENU_ERASE);
        submit(&mut m, "  erase everything\n");
        assert!(m.backend().calls.contains(&Call::Erase));
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::UnlockData | Call::CheckPassword(_))));
        let (ok, title) = done_title(&m);
        assert!(ok && title == "Everything was erased");
    }

    #[test]
    fn erase_can_be_backed_out_of() {
        let mut m = machine();
        pick(&mut m, MENU_ERASE);
        step(&mut m, Event::Back);
        assert!(at_menu(&m));
        assert!(!m.backend().calls.contains(&Call::Erase));
    }

    #[test]
    fn a_failed_erase_is_reported_as_a_failure() {
        let mut m = machine();
        m.backend_mut().fail("erase_everything", Error::failed("mkfs.ext4 exited 1"));
        pick(&mut m, MENU_ERASE);
        submit(&mut m, ERASE_PHRASE);
        let (ok, _) = done_title(&m);
        assert!(!ok);
        assert_eq!(m.view().lines, ["mkfs.ext4 exited 1"]);
    }

    #[test]
    fn fsck_reports_each_outcome() {
        for (outcome, ok, word) in [
            (FsckOutcome::Clean, true, "No problems"),
            (FsckOutcome::Repaired, true, "repaired"),
            (FsckOutcome::Damaged, false, "could not be repaired"),
        ] {
            let mut m = machine();
            m.backend_mut().fsck = outcome;
            pick(&mut m, MENU_FSCK);
            let (got_ok, title) = done_title(&m);
            assert_eq!(got_ok, ok);
            assert!(title.contains(word), "{title}");
            assert!(m.backend().calls.contains(&Call::Fsck));
        }
    }

    #[test]
    fn copy_to_usb_picks_a_drive_then_copies() {
        let mut m = machine();
        pick(&mut m, MENU_COPY);
        let Kind::Choice { items } = m.view().kind else { panic!() };
        assert_eq!(items.len(), 2);
        pick(&mut m, 1);
        let want = m.backend().usb[1].path.clone();
        assert!(m.backend().calls.contains(&Call::CopyFiles(want)));
        assert!(done_title(&m).0);
    }

    #[test]
    fn copy_with_no_drive_plugged_in_says_to_plug_one_in() {
        let mut m = machine();
        m.backend_mut().usb.clear();
        pick(&mut m, MENU_COPY);
        let (ok, _) = done_title(&m);
        assert!(!ok);
        assert!(m.view().lines[0].contains("Plug one in"));
    }

    #[test]
    fn a_copy_that_runs_out_of_room_is_a_failure_with_the_reason() {
        let mut m = machine();
        m.backend_mut().fail("copy_files_to_usb", Error::refused("The drive has 2 GB free; your files need 9 GB."));
        pick(&mut m, MENU_COPY);
        pick(&mut m, 0);
        assert!(!done_title(&m).0);
        assert!(m.view().lines[0].contains("9 GB"));
    }

    #[test]
    fn reinstall_names_the_version_and_waits_for_a_yes() {
        let mut m = machine();
        pick(&mut m, MENU_REINSTALL);
        pick(&mut m, 0);
        let v = m.view();
        assert!(matches!(v.kind, Kind::Confirm { .. }));
        assert!(v.lines[0].contains("0.7.1"));
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::Reinstall(_))));

        step(&mut m, Event::Yes);
        assert!(m.backend().calls.iter().any(|c| matches!(c, Call::Reinstall(_))));
        let (ok, title) = done_title(&m);
        assert!(ok && title == "Pyxis was reinstalled");
    }

    #[test]
    fn reinstall_with_no_image_on_the_drive_stops_before_asking() {
        let mut m = machine();
        m.backend_mut().image = None;
        pick(&mut m, MENU_REINSTALL);
        pick(&mut m, 0);
        assert!(!done_title(&m).0);
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::Reinstall(_))));
    }

    #[test]
    fn reinstall_cancel_changes_nothing() {
        let mut m = machine();
        pick(&mut m, MENU_REINSTALL);
        pick(&mut m, 0);
        step(&mut m, Event::No);
        assert!(at_menu(&m));
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::Reinstall(_))));
    }

    #[test]
    fn a_bad_signature_is_shown_not_swallowed() {
        let mut m = machine();
        m.backend_mut().fail("reinstall_from_usb", Error::refused("The install files are not signed by Pyxis."));
        pick(&mut m, MENU_REINSTALL);
        pick(&mut m, 0);
        step(&mut m, Event::Yes);
        assert!(!done_title(&m).0);
        assert!(m.view().lines[0].contains("not signed"));
    }

    #[test]
    fn logs_pick_a_source_and_scroll_back_to_the_list() {
        let mut m = machine();
        pick(&mut m, MENU_LOGS);
        pick(&mut m, 0);
        assert!(matches!(m.view().kind, Kind::Log));
        assert!(!m.view().lines.is_empty());
        assert!(m.backend().calls.contains(&Call::BootLogs(LogSource::LastBoot)));
        step(&mut m, Event::Back);
        assert!(matches!(m.view().kind, Kind::Choice { .. }));
        step(&mut m, Event::Back);
        assert!(at_menu(&m));
    }

    #[test]
    fn the_recovery_log_needs_no_files_even_when_they_are_locked() {
        let mut m = machine();
        m.backend_mut().lock_data("pw");
        pick(&mut m, MENU_LOGS);
        pick(&mut m, 2);
        assert!(matches!(m.view().kind, Kind::Log));
        assert!(!m.backend().calls.contains(&Call::DataState));
    }

    #[test]
    fn last_boots_log_on_a_locked_disk_asks_for_the_passphrase() {
        let mut m = machine();
        m.backend_mut().lock_data("pw");
        pick(&mut m, MENU_LOGS);
        pick(&mut m, 0);
        assert!(matches!(m.view().kind, Kind::Secret { .. }));
        submit(&mut m, "pw");
        assert!(matches!(m.view().kind, Kind::Log));
    }

    #[test]
    fn an_empty_log_says_so() {
        let mut m = machine();
        m.backend_mut().logs.clear();
        pick(&mut m, MENU_LOGS);
        pick(&mut m, 1);
        assert!(!done_title(&m).0);
    }

    #[test]
    fn the_shell_asks_for_the_password_and_refuses_a_wrong_one() {
        let mut m = machine();
        pick(&mut m, MENU_SHELL);
        let v = m.view();
        assert!(matches!(v.kind, Kind::Secret { .. }));
        assert!(v.lines[0].contains("geckouser"));

        submit(&mut m, "nope");
        assert!(matches!(m.view().kind, Kind::Secret { .. }));
        let err = m.view().error.unwrap();
        assert!(err.contains("not the password") && err.contains("4 tries"), "{err}");
        assert!(!m.backend().calls.contains(&Call::RootShell));
    }

    #[test]
    fn the_right_password_opens_the_shell_and_returns_to_the_menu() {
        let mut m = machine();
        pick(&mut m, MENU_SHELL);
        submit(&mut m, "pyxis");
        assert!(m.backend().calls.contains(&Call::RootShell));
        assert!(at_menu(&m));
    }

    #[test]
    fn too_many_wrong_passwords_lock_out_even_the_right_one() {
        let mut m = machine();
        pick(&mut m, MENU_SHELL);
        for _ in 0..5 {
            submit(&mut m, "nope");
        }
        let err = m.view().error.unwrap();
        assert!(err.contains("Wait"), "{err}");
        submit(&mut m, "pyxis");
        assert!(!m.backend().calls.contains(&Call::RootShell));
        assert!(m.view().error.unwrap().contains("Wait"));
    }

    #[test]
    fn the_last_try_reads_as_singular() {
        let mut m = machine();
        pick(&mut m, MENU_SHELL);
        for _ in 0..4 {
            submit(&mut m, "nope");
        }
        assert!(m.view().error.unwrap().contains("1 try left"));
    }

    #[test]
    fn dev_mode_opens_the_shell_without_asking() {
        let mut m = machine();
        m.backend_mut().auth = AuthMode::Dev;
        pick(&mut m, MENU_SHELL);
        assert!(m.backend().calls.contains(&Call::RootShell));
        assert!(!m.backend().calls.iter().any(|c| matches!(c, Call::CheckPassword(_))));
        assert!(at_menu(&m));
    }

    #[test]
    fn an_account_with_no_password_is_refused_and_pointed_at_settings() {
        let mut m = machine();
        m.backend_mut().auth = AuthMode::NoPassword { user: "geckouser".into() };
        pick(&mut m, MENU_SHELL);
        let (ok, _) = done_title(&m);
        assert!(!ok);
        assert!(m.view().lines[0].contains("Users & Lock"));
        assert!(!m.backend().calls.contains(&Call::RootShell));
    }

    #[test]
    fn backing_out_of_the_password_never_opens_the_shell() {
        let mut m = machine();
        pick(&mut m, MENU_SHELL);
        step(&mut m, Event::Back);
        assert!(at_menu(&m));
        assert!(!m.backend().calls.contains(&Call::RootShell));
    }

    #[test]
    fn restart_and_turn_off_end_the_session() {
        let mut m = machine();
        pick(&mut m, MENU_RESTART);
        assert_eq!(m.exit(), Some(Exit::Reboot));
        assert!(m.backend().calls.contains(&Call::Reboot));
        // After exit, nothing else is acted on.
        pick(&mut m, MENU_OFF);
        assert_eq!(m.exit(), Some(Exit::Reboot));
        assert!(!m.backend().calls.contains(&Call::PowerOff));

        let mut m = machine();
        pick(&mut m, MENU_OFF);
        assert_eq!(m.exit(), Some(Exit::PowerOff));
    }

    #[test]
    fn long_actions_report_progress_before_the_backend_does() {
        let mut m = machine();
        pick(&mut m, MENU_ERASE);
        let mut seen = Vec::new();
        m.handle(Event::Submit(ERASE_PHRASE.into()), &mut |p| seen.push(p.text));
        assert_eq!(seen.first().map(String::as_str), Some("Erasing everything"));
        assert!(seen.len() >= 2, "the backend's own steps follow: {seen:?}");
    }

    #[test]
    fn passwords_never_reach_a_debug_line() {
        let e = Event::Submit("hunter2".into());
        assert_eq!(format!("{e:?}"), "Submit(<7 chars>)");
    }

    #[test]
    fn every_screen_can_be_backed_out_of_to_a_working_menu() {
        // Walk each menu item, press Back until the menu, and check the
        // machine is still usable and no destructive call was made.
        for item in 0..8 {
            let mut m = machine();
            pick(&mut m, item);
            for _ in 0..4 {
                if at_menu(&m) {
                    break;
                }
                step(&mut m, Event::Back);
            }
            assert!(at_menu(&m), "menu item {item} left the user stuck");
            let c = &m.backend().calls;
            assert!(
                !c.iter().any(|c| matches!(
                    c,
                    Call::Reset | Call::Erase | Call::RootShell | Call::Reinstall(_) | Call::CopyFiles(_)
                )),
                "item {item}: {c:?}"
            );
        }
    }
}
