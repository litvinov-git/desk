//! What takes the apps' place when Space is pressed: the menu of the hub's own widgets and actions, and the widgets it
//! shows (their lists are `deskkit`'s; the processes are the hub's own `Tasks`). And what is done outside for them: the
//! pickers' threads, the screenshot, the lock and the power.
//!
//! The pickers run nothing until [`Panes::go_live`], which only the running hub calls; before that what they are asked
//! is only noted, so a test never touches the machine.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use deskkit::{
    actions::{Action, Menu},
    networks::{self, Networks},
    outputs::{self, Outputs},
};
use egui::Context;
use protocol::{Command, Outcome, Reply, Request};

use crate::{apps, audio, net};

/// What has the apps' place.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pane {
    #[default]
    Apps,
    Menu,
    /// The processes.
    Top,
    Net,
    Audio,
}

/// What a picker was asked, noted where nothing runs.
#[cfg(test)]
#[derive(Debug, PartialEq)]
pub enum Sent {
    Network(networks::Act),
    Output(outputs::Act),
}

#[derive(Default)]
pub struct Panes {
    pub shown: Pane,
    pub menu: Menu,
    pub networks: Networks,
    pub outputs: Outputs,
    /// Given to the pickers' threads to repaint with; without it none is started.
    live: Option<Context>,
    net: Option<net::Picker>,
    audio: Option<audio::Picker>,
    #[cfg(test)]
    pub sent: Vec<Sent>,
}

impl Panes {
    pub fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    /// Shows `pane` fresh. A picker lives only while its list is shown; what it was doing is still done.
    pub fn open(&mut self, pane: Pane) {
        (self.shown, self.net, self.audio) = (pane, None, None);
        (self.menu, self.networks, self.outputs) = Default::default();
        match pane {
            Pane::Net => {
                self.net = self.live.clone().map(|ctx| net::Picker::new(move || ctx.request_repaint()));
                match &self.net {
                    Some(picker) => picker.list(),
                    None => self.note_network(networks::Act::Rescan),
                }
            }
            Pane::Audio => {
                self.audio = self.live.clone().map(|ctx| audio::Picker::new(move || ctx.request_repaint()));
                if let Some(picker) = &self.audio {
                    picker.list();
                }
            }
            Pane::Apps | Pane::Menu | Pane::Top => {}
        }
    }

    /// Takes in what the pickers have reported.
    pub fn update(&mut self) {
        for event in self.net.iter().flat_map(net::Picker::take) {
            self.networks.got(event);
        }
        for event in self.audio.iter().flat_map(audio::Picker::take) {
            self.outputs.got(event);
        }
    }

    pub fn ask_network(&mut self, act: networks::Act) {
        let Some(picker) = &self.net else { return self.note_network(act) };
        match act {
            networks::Act::Rescan => picker.list(),
            networks::Act::Connect { ssid, password } => picker.connect(&ssid, password),
            networks::Act::Disconnect(ssid) => picker.disconnect(&ssid),
            networks::Act::Forget(ssid) => picker.forget(&ssid),
        }
    }

    pub fn ask_output(&mut self, act: outputs::Act) {
        let Some(picker) = &self.audio else { return self.note_output(act) };
        let outputs::Act::Set(name) = act;
        picker.set_default(&name);
    }

    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn note_network(&mut self, _act: networks::Act) {
        #[cfg(test)]
        self.sent.push(Sent::Network(_act));
    }

    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn note_output(&mut self, _act: outputs::Act) {
        #[cfg(test)]
        self.sent.push(Sent::Output(_act));
    }
}

/// Does what leaves the hub. The widgets (`Top`, `Net`, `Audio`) are the hub's own and are nothing here.
pub fn perform(action: Action) {
    match action {
        Action::Screen => apps::run("desk-screenshot"),
        // The compositor starts the lock itself; under another one, the lock client asks for it.
        Action::Lock => {
            if !lock_by_compositor() {
                apps::run("desk-lock");
            }
        }
        // logind's, which elogind also answers.
        Action::Reboot => apps::run("loginctl reboot"),
        Action::Shut => apps::run("loginctl poweroff"),
        Action::Top | Action::Net | Action::Audio => {}
    }
}

/// Asks the compositor's socket to lock; whether it did.
fn lock_by_compositor() -> bool {
    let ask = || {
        let mut stream = UnixStream::connect(std::env::var_os("COMPOSITOR_SOCKET")?).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
        stream.write_all(&protocol::encode(&Request { id: 1, command: Command::Lock })).ok()?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).ok()?;
        serde_json::from_str::<Reply>(&line).ok()
    };
    matches!(ask(), Some(Reply { outcome: Outcome::Ok(_), .. }))
}
