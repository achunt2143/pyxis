//! One machine, any number of screens.
//!
//! The machine lives on its own thread. Anything that wants to drive it (the
//! Slint window, the serial console) holds a `Sender<Event>`; anything that
//! wants to show it registers a sink that is told every new screen and every
//! progress line. So the harness can type `2` on the serial line while the
//! screen follows, and the two can never disagree: there is one state.

use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
};

use crate::{
    backend::{Backend, Progress},
    machine::{Event, Exit, Machine, View},
};

/// What drives the machine: a decoded event (the screen) or a raw line
/// (the serial console). A line is decoded *here*, against the screen the
/// machine is on when the line's turn comes, so input typed ahead (a piped
/// script, a harness sending lines back to back) is read in order.
#[derive(Clone, Debug)]
pub enum Input {
    Event(Event),
    Line(String),
}

impl From<Event> for Input {
    fn from(e: Event) -> Input {
        Input::Event(e)
    }
}

/// What a sink hears.
#[derive(Clone, Debug)]
pub enum Update {
    View(View),
    Progress(Progress),
    /// A line that means nothing on the current screen.
    Rejected,
    /// The machine is going down; the last thing sent.
    Exit(Exit),
}

pub type Sink = Box<dyn FnMut(&Update) + Send>;

pub struct Hub<B: Backend + Send + 'static> {
    pub events: Sender<Input>,
    worker: JoinHandle<(Machine<B>, Option<Exit>)>,
}

impl<B: Backend + Send + 'static> Hub<B> {
    /// Starts the machine's thread and sends every sink the first screen.
    pub fn start(machine: Machine<B>, sinks: Vec<Sink>) -> Hub<B> {
        let (tx, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("carina-machine".into())
            .spawn(move || run(machine, rx, sinks))
            .expect("spawn the machine thread");
        Hub { events: tx, worker }
    }

    /// Waits for the machine to finish (an `Exit`, or every sender gone).
    pub fn join(self) -> (Machine<B>, Option<Exit>) {
        drop(self.events);
        self.worker.join().expect("the machine thread panicked")
    }
}

fn broadcast(sinks: &mut [Sink], u: Update) {
    sinks.iter_mut().for_each(|s| s(&u));
}

fn run<B: Backend>(mut m: Machine<B>, rx: Receiver<Input>, mut sinks: Vec<Sink>) -> (Machine<B>, Option<Exit>) {
    broadcast(&mut sinks, Update::View(m.view()));
    while m.exit().is_none() {
        let Ok(input) = rx.recv() else { break };
        // Input typed ahead of a long action waits its turn in the channel.
        let event = match input {
            Input::Event(e) => e,
            Input::Line(line) => match crate::text::parse(&m.view(), &line) {
                Some(e) => e,
                None => {
                    broadcast(&mut sinks, Update::Rejected);
                    broadcast(&mut sinks, Update::View(m.view()));
                    continue;
                }
            },
        };
        m.handle(event, &mut |p| broadcast(&mut sinks, Update::Progress(p)));
        broadcast(&mut sinks, Update::View(m.view()));
    }
    let exit = m.exit();
    if let Some(e) = exit {
        broadcast(&mut sinks, Update::Exit(e));
    }
    (m, exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Call, FakeBackend};
    use crate::machine::Kind;
    use std::sync::{Arc, Mutex};

    fn recorder() -> (Sink, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let sink: Sink = Box::new(move |u| {
            let line = match u {
                Update::View(v) => format!("view:{}", v.title),
                Update::Progress(p) => format!("progress:{}", p.text),
                Update::Rejected => "rejected".to_string(),
                Update::Exit(e) => format!("exit:{e:?}"),
            };
            l.lock().unwrap().push(line);
        });
        (sink, log)
    }

    #[test]
    fn two_sinks_hear_the_same_story_and_the_machine_stops_on_exit() {
        let (a, la) = recorder();
        let (b, lb) = recorder();
        let hub = Hub::start(Machine::new(FakeBackend::demo()), vec![a, b]);
        hub.events.send(Event::Pick(8).into()).unwrap(); // Restart
        let (m, exit) = hub.join();
        assert_eq!(exit, Some(Exit::Reboot));
        assert!(m.backend().calls.contains(&Call::Reboot));
        let a = la.lock().unwrap().clone();
        assert_eq!(a, *lb.lock().unwrap());
        assert_eq!(a.first().unwrap(), "view:Pyxis Recovery");
        assert_eq!(a.last().unwrap(), "exit:Reboot");
    }

    #[test]
    fn progress_arrives_before_the_screen_that_follows_the_action() {
        let (a, la) = recorder();
        let hub = Hub::start(Machine::new(FakeBackend::demo()), vec![a]);
        hub.events.send(Event::Pick(7).into()).unwrap(); // Erase
        hub.events.send(Event::Submit(crate::machine::ERASE_PHRASE.into()).into()).unwrap();
        let (m, _) = hub.join(); // no exit: senders dropped
        assert!(matches!(m.view().kind, Kind::Done { ok: true }));
        let log = la.lock().unwrap().clone();
        let p = log.iter().position(|l| l == "progress:Erasing everything").unwrap();
        let done = log.iter().position(|l| l == "view:Everything was erased").unwrap();
        assert!(p < done, "{log:?}");
    }

    #[test]
    fn lines_typed_ahead_are_read_against_the_screen_each_one_lands_on() {
        let (a, la) = recorder();
        let hub = Hub::start(Machine::new(FakeBackend::demo()), vec![a]);
        // Shell, a wrong password, nonsense on the secret screen is still a
        // password, back out, then "8" must mean Erase (menu), not a password.
        for l in ["7", "wrong", "/back", "8", "nope", "erase everything"] {
            hub.events.send(Input::Line(l.into())).unwrap();
        }
        hub.events.send(Input::Line("zzz".into())).unwrap(); // a Done screen: any line continues
        hub.events.send(Input::Line("zzz".into())).unwrap(); // a menu: nonsense
        let (m, _) = hub.join();
        assert!(m.backend().calls.contains(&Call::Erase));
        assert_eq!(m.backend().calls.iter().filter(|c| matches!(c, Call::CheckPassword(_))).count(), 1);
        let log = la.lock().unwrap().clone();
        assert_eq!(log.iter().filter(|l| *l == "rejected").count(), 1, "{log:?}");
    }
}
