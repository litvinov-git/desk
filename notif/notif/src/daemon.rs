//! The main loop: one thread that owns the [`Center`]. D-Bus calls, control connections and the presenter's feedback
//! reach it as [`Msg`]s on one channel; it sleeps until a message or the next expiry, and never otherwise wakes.

use std::{
    io::{self, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use notif_core::{
    Center, CenterError, Config, Effect, Notice, Now,
    wire::{Command, ErrorCode, Event, ImageData, Reply, Request, Target, Ui, base64},
};
use serde_json::Value;

use crate::popup::{Presenter, Reaction};

/// What the main loop is told.
pub enum Msg {
    /// `Notify`: the answer is the id.
    Notify {
        notice: Notice,
        reply: async_channel::Sender<u32>,
    },
    /// `CloseNotification`.
    Close {
        id: u32,
        reply: async_channel::Sender<Result<(), String>>,
    },
    /// A request on the control socket. `stream` is a second handle of the connection, given for `subscribe`: the
    /// loop then answers on it itself and keeps it for events (and drops `reply`).
    Control {
        request: Request,
        stream: Option<UnixStream>,
        reply: Sender<Reply>,
    },
    /// The presenter's feedback.
    Reaction(Reaction),
    Stop,
}

/// Where signals go: the bus, or nowhere in tests.
pub trait Signals {
    fn emit(&self, signal: &notif_core::Signal);
}

impl Signals for crate::dbus::Bus {
    fn emit(&self, signal: &notif_core::Signal) {
        crate::dbus::Bus::emit(self, signal);
    }
}

pub struct Daemon<S: Signals> {
    center: Center,
    config_path: PathBuf,
    signals: S,
    presenter: Box<dyn Presenter>,
    subscribers: Vec<UnixStream>,
    start: Instant,
}

impl<S: Signals> Daemon<S> {
    pub fn new(config: Config, config_path: PathBuf, signals: S, mut presenter: Box<dyn Presenter>) -> Self {
        presenter.present(&notif_core::Visible::default());
        Daemon {
            center: Center::new(config),
            config_path,
            signals,
            presenter,
            subscribers: Vec::new(),
            start: Instant::now(),
        }
    }

    fn now(&self) -> Now {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Now { mono: self.start.elapsed().as_millis() as u64, unix }
    }

    /// Runs until `Stop` or until every sender is gone.
    pub fn run(mut self, messages: Receiver<Msg>) {
        loop {
            let now = self.now();
            let waited = match self.center.next_deadline() {
                Some(deadline) => messages.recv_timeout(Duration::from_millis(deadline.saturating_sub(now.mono))),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match waited {
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(msg) => self.handle(msg),
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = self.now();
            self.center.tick(now);
            self.flush();
        }
    }

    pub fn handle(&mut self, msg: Msg) {
        let now = self.now();
        match msg {
            Msg::Notify { notice, reply } => {
                let id = self.center.notify(notice, now);
                // Answered before the signals that follow from it go out.
                let _ = reply.send_blocking(id);
            }
            Msg::Close { id, reply } => {
                let _ = reply.send_blocking(self.center.close(id).map_err(|e| e.to_string()));
            }
            Msg::Control { request, stream, reply } => self.control(request, stream, reply, now),
            Msg::Reaction(reaction) => {
                let done = match reaction {
                    Reaction::Clicked(id) => {
                        let has_default = self.has_default(id);
                        if has_default {
                            self.center.invoke(Some(id), None).map(drop)
                        } else {
                            self.center.dismiss(Target::Id(id)).map(drop)
                        }
                    }
                    Reaction::Dismissed(id) => self.center.dismiss(Target::Id(id)).map(drop),
                    Reaction::DismissedGroup(id) => self.center.dismiss(Target::Group(id)).map(drop),
                    Reaction::Action(id, key) => self.center.invoke(Some(id), Some(&key)).map(drop),
                };
                if let Err(err) = done {
                    // Gone already, or an action it does not have: the popup was a moment behind.
                    eprintln!("desk-notify: popup feedback ignored: {err}");
                }
            }
            Msg::Stop => {}
        }
        self.flush();
    }

    fn has_default(&self, id: u32) -> bool {
        self.center.list().iter().any(|i| i.id == id && i.actions.iter().any(|a| a.key == "default"))
    }

    fn control(&mut self, request: Request, stream: Option<UnixStream>, reply: Sender<Reply>, now: Now) {
        let id = request.id;
        if request.command == Command::Subscribe {
            let Some(mut stream) = stream else {
                let _ = reply.send(Reply::err(id, ErrorCode::BadArguments, "subscribe needs a connection"));
                return;
            };
            let line = encode(&Reply::ok(id, &self.center.snapshot()));
            // Registered in the same turn as the snapshot is taken: no event falls between.
            if stream.set_nonblocking(true).is_ok() && write_line(&mut stream, &line).is_ok() {
                self.subscribers.push(stream);
            }
            return;
        }
        let reply_to = match self.execute(request.command, now) {
            Ok(value) => Reply::ok(id, &value),
            Err((code, message)) => Reply::err(id, code, message),
        };
        let _ = reply.send(reply_to);
    }

    fn execute(&mut self, command: Command, now: Now) -> Result<Value, (ErrorCode, String)> {
        let center_error = |e: CenterError| {
            let code = match e {
                CenterError::NotFound(_) => ErrorCode::NotFound,
                CenterError::NoAction(_) | CenterError::Nothing | CenterError::BadMode(_) => ErrorCode::BadArguments,
            };
            (code, e.to_string())
        };
        Ok(match command {
            Command::Ping => Value::Null,
            Command::Ui(ui) => {
                self.presenter.ui(&ui);
                match ui {
                    Ui::Level(level) => self.broadcast(&Event::Level(level)),
                }
                Value::Null
            }
            Command::Dismiss { target } => json(&self.center.dismiss(target).map_err(center_error)?),
            Command::Invoke { notification, action } => {
                json(&self.center.invoke(notification, action.as_deref()).map_err(center_error)?)
            }
            Command::List => json(&self.center.list()),
            Command::History => json(&self.center.history()),
            Command::Restore { notification: id } => json(&self.center.restore(id, now).map_err(center_error)?),
            Command::MarkRead { notification: id } => json(&self.center.mark_read(id).map_err(center_error)?),
            Command::ClearHistory => {
                self.center.clear_history();
                Value::Null
            }
            Command::Forget { notification: id } => json(&self.center.forget(id).map_err(center_error)?),
            Command::Mode { op } => json(&self.center.mode(op).map_err(center_error)?),
            Command::Reload => {
                let config = Config::load(&self.config_path).map_err(|e| (ErrorCode::Failed, e.to_string()))?;
                self.center.set_config(config);
                Value::Null
            }
            Command::Image { notification: id } => {
                let image =
                    self.center.image(id).ok_or((ErrorCode::NotFound, format!("notification {id} has no image")))?;
                json(&ImageData { width: image.width, height: image.height, rgba: base64(&image.rgba) })
            }
            Command::Subscribe => unreachable!("handled before"),
        })
    }

    /// Sends what the center says must go out: signals, events, the shown list.
    fn flush(&mut self) {
        for effect in self.center.take_effects() {
            match effect {
                Effect::Signal(signal) => self.signals.emit(&signal),
                Effect::Event(event) => self.broadcast(&event),
                Effect::Visible(mut visible) => {
                    visible.now = self.now().mono;
                    self.presenter.present(&visible);
                }
            }
        }
    }

    fn broadcast(&mut self, event: &Event) {
        if self.subscribers.is_empty() {
            return;
        }
        let line = encode(event);
        // A subscriber that cannot take a line at once (a full buffer) or is gone is dropped.
        self.subscribers.retain_mut(|stream| write_line(stream, &line).is_ok());
    }
}

fn encode<T: serde::Serialize>(message: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).expect("wire types serialize");
    line.push(b'\n');
    line
}

fn write_line(stream: &mut UnixStream, line: &[u8]) -> io::Result<()> {
    stream.write_all(line)
}

fn json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("wire types serialize")
}
