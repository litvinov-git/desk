//! The seam to the popups. The daemon decides what is on screen (`notif_core::Center`); a [`Presenter`] draws it and
//! reports what the user did through a [`Feedback`]. The contract is written out in `notif/docs/popup.md`.

use std::sync::mpsc::Sender;

use notif_core::{Visible, wire::Ui};

use crate::daemon::Msg;

/// Draws what the daemon says is on screen.
///
/// `present` is called on the daemon's main thread, every time the list of what is shown changes (a notification
/// arrives that gets room, one is replaced, closed or expires, the mode or the config changes, or the room does) and
/// once at the start with the empty list. It gets the whole list every time, in order from the top, with the number
/// waiting. It must return at once: hand the list over to a thread or an event loop of its own and wake it. It is not
/// called for a change nobody sees: equal lists are not repeated.
pub trait Presenter: Send {
    fn present(&mut self, visible: &Visible);

    /// Shows a card of the system's UI (a level, ...) for a moment, replacing the one shown. It is not a notification:
    /// the daemon keeps nothing of it and the presenter owns its timer. Called on the daemon's thread; return at once.
    fn ui(&mut self, _ui: &Ui) {}
}

/// The presenter's way back. Cheap to clone and `Send`: give a clone to the UI's thread. Every call is answered by
/// the daemon as if the user had asked it with `notifctl`, so signals and subscribers hear of it; a call about a
/// notification that is already gone is ignored. None of them blocks.
#[derive(Clone)]
pub struct Feedback {
    pub(crate) tx: Sender<Msg>,
}

impl Feedback {
    /// The user clicked the notification: runs its `default` action if it has one, else dismisses it.
    pub fn clicked(&self, id: u32) {
        let _ = self.tx.send(Msg::Reaction(Reaction::Clicked(id)));
    }

    /// The user closed it (the close button, a key, a swipe): reason 2.
    pub fn dismissed(&self, id: u32) {
        let _ = self.tx.send(Msg::Reaction(Reaction::Dismissed(id)));
    }

    /// The user closed all of the group it is in.
    pub fn dismissed_group(&self, id: u32) {
        let _ = self.tx.send(Msg::Reaction(Reaction::DismissedGroup(id)));
    }

    /// The user pressed the button of one of its actions.
    pub fn action(&self, id: u32, key: &str) {
        let _ = self.tx.send(Msg::Reaction(Reaction::Action(id, key.to_string())));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaction {
    Clicked(u32),
    Dismissed(u32),
    DismissedGroup(u32),
    Action(u32, String),
}

/// Does nothing but say, on stderr, what it would show: for running the daemon before there is a popup surface.
pub struct LogPresenter;

impl Presenter for LogPresenter {
    fn present(&mut self, visible: &Visible) {
        let line: Vec<String> = visible
            .items
            .iter()
            .map(|s| {
                format!("{} [{}] {}", s.notification.id, s.notification.notice.app_name, s.notification.notice.summary)
            })
            .collect();
        eprintln!("desk-notify: shown ({} waiting): {}", visible.waiting, line.join(" | "));
    }
}

/// Shows nothing at all.
pub struct NullPresenter;

impl Presenter for NullPresenter {
    fn present(&mut self, _: &Visible) {}
}
