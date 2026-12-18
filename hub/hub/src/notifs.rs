//! The seam between the hub and whatever keeps the notifications: the center's column (`deskkit::notification`) gets
//! what there is from a [`Source`] and asks it to do what the user did. Only [`Daemon`] knows the notification
//! daemon; `docs/notifications.md` says what it does.

mod daemon;
mod said;

pub use daemon::Daemon;

#[cfg(test)]
use deskkit::notification::Notification;
use deskkit::notification::{Act, Event};
use egui::Context;

/// Where the center's notifications come from and where its acts go.
pub trait Source {
    /// Lets the source start what it needs (a connection, a thread): only on the hub that runs, never in a test.
    /// `ctx` is asked to repaint when something has come.
    fn go_live(&mut self, _ctx: &Context) {}

    /// The center's column is on or off (the config is followed while the hub runs): a source that holds a connection
    /// opens it only while it is wanted.
    fn wanted(&mut self, _on: bool) {}

    /// What has changed since the last call, if anything: the whole list again, newest first, or that there is no
    /// service. Called once a frame, so it must not wait.
    fn poll(&mut self) -> Option<Event>;

    /// Does what the user asked. The center has already shown it done (a dismissed card is gone, a read one is read), so
    /// a source that cannot does not tell the center: the next list does.
    fn ask(&mut self, act: Act);
}

/// The source of a hub that has none yet: the center says that there is no service.
#[derive(Default)]
pub struct Offline {
    told: bool,
}

impl Source for Offline {
    fn poll(&mut self) -> Option<Event> {
        (!std::mem::replace(&mut self.told, true)).then(|| Event::Off("No notification service".into()))
    }

    fn ask(&mut self, _: Act) {}
}

/// Notifications kept in memory, for tests: it lists what it is given, and an act changes the list as a daemon would.
#[cfg(test)]
pub struct Fake {
    items: Vec<Notification>,
    dnd: bool,
    changed: bool,
    /// What was asked of it, in order.
    pub asked: Vec<Act>,
}

#[cfg(test)]
impl Fake {
    pub fn new(items: Vec<Notification>) -> Self {
        Self { items, dnd: false, changed: true, asked: Vec::new() }
    }
}

#[cfg(test)]
impl Source for Fake {
    fn poll(&mut self) -> Option<Event> {
        std::mem::take(&mut self.changed).then(|| Event::Listed { items: self.items.clone(), dnd: self.dnd })
    }

    fn ask(&mut self, act: Act) {
        match &act {
            Act::Open(id) | Act::Read(id) => {
                self.items.iter_mut().filter(|n| n.id == *id).for_each(|n| n.unread = false)
            }
            Act::Dismiss(id) => self.items.retain(|n| n.id != *id),
            Act::Clear => self.items.clear(),
            Act::Invoke { .. } => {}
            Act::Dnd(on) => self.dnd = *on,
        }
        self.asked.push(act);
    }
}
