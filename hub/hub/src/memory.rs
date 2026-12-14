//! The processes' shares of the memory (`deskkit::system::split`) for a list of them: shared pages divided among those
//! that have them, and the shared libraries apart where the list asks for that. Reading it takes a while, so each reading
//! has a thread of its own, and there is one only while such a list is shown.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

use deskkit::{
    system::{self, Process, Split},
    tasks::Tasks,
};
use egui::Context;

/// How often it is read anew, and with the libraries apart, which costs a few times as much.
const EVERY: Duration = Duration::from_secs(4);
const EVERY_APART: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Shares {
    /// Set on the hub that runs: a test reads nothing of the machine.
    live: Option<Context>,
    coming: Option<Receiver<Split>>,
    asked: Option<Instant>,
}

impl Shares {
    pub fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    /// Called while `tasks` is shown: hands it what has been read, and reads again when that is due.
    pub fn follow(&mut self, tasks: &mut Tasks, processes: &[Process]) {
        match self.coming.as_ref().map(Receiver::try_recv) {
            Some(Ok(split)) => {
                tasks.got(split);
                self.coming = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.coming = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        let apart = tasks.split;
        let every = if apart { EVERY_APART } else { EVERY };
        let fresh = tasks.has_shares() && self.asked.is_some_and(|at| at.elapsed() < every);
        if self.coming.is_some() || processes.is_empty() || fresh {
            return;
        }
        let Some(ctx) = self.live.clone() else { return };
        let asked: Vec<_> = processes.iter().map(|p| (p.pid, p.started)).collect();
        let (send, coming) = mpsc::channel();
        std::thread::spawn(move || {
            if send.send(system::split(&asked, apart)).is_ok() {
                ctx.request_repaint();
            }
        });
        (self.coming, self.asked) = (Some(coming), Some(Instant::now()));
    }
}
