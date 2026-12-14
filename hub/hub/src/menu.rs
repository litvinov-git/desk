//! What takes the apps' place when Space is pressed: the menu of the hub's own widgets and actions, and the widgets it
//! shows (`tools`; the processes are the hub's own `Tasks`). And what is done outside for the actions: the screenshot,
//! the lock, the logout and the power.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use deskkit::actions::{Action, Menu, Opening};
use egui::Context;
use protocol::{Command, Outcome, Reply, Request};

use crate::{
    apps,
    tools::{self, Tool},
};

/// What has the apps' place.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pane {
    #[default]
    Apps,
    Menu,
    /// The processes.
    Top,
    Net,
    Blu,
    Audio,
    Clp,
    Wrk,
    Pic,
    Mus,
}

#[derive(Default)]
pub struct Panes {
    pub shown: Pane,
    pub menu: Menu,
    /// How typing in the menu opens an action.
    opening: Opening,
    pub net: tools::net::Net,
    pub blu: tools::blu::Blu,
    pub audio: tools::audio::Audio,
    pub clp: tools::clp::Clp,
    pub wrk: tools::wrk::Wrk,
    pub pic: tools::pic::Pic,
    pub mus: tools::mus::Mus,
}

impl Panes {
    /// Lets the tools run their programs and threads: only on the hub that runs.
    /// Without `clipboard`, the clipboard's history is left alone: it is watched once in the process.
    pub fn go_live(&mut self, ctx: &Context, clipboard: bool) {
        for pane in [Pane::Net, Pane::Blu, Pane::Audio, Pane::Clp, Pane::Wrk, Pane::Pic, Pane::Mus] {
            if pane == Pane::Clp && !clipboard {
                continue;
            }
            if let Some(tool) = self.tool_of(pane) {
                tool.go_live(ctx);
            }
        }
    }

    /// Has the menu open what is typed as `opening` says.
    pub fn open_by(&mut self, opening: Opening) {
        (self.opening, self.menu.how) = (opening, opening);
    }

    /// Shows `pane` fresh. A tool lives only while it is shown; what it was doing is still done.
    pub fn open(&mut self, pane: Pane) {
        if let Some(tool) = self.tool() {
            tool.close();
        }
        self.shown = pane;
        self.menu = Menu::default();
        self.menu.how = self.opening;
        if let Some(tool) = self.tool() {
            tool.open();
        }
    }

    /// Takes in what the tools' backends have reported.
    pub fn update(&mut self) {
        if let Some(tool) = self.tool() {
            tool.update();
        }
    }

    /// The tool shown, if a tool is.
    pub fn tool(&mut self) -> Option<&mut dyn Tool> {
        self.tool_of(self.shown)
    }

    fn tool_of(&mut self, pane: Pane) -> Option<&mut dyn Tool> {
        Some(match pane {
            Pane::Apps | Pane::Menu | Pane::Top => return None,
            Pane::Net => &mut self.net,
            Pane::Blu => &mut self.blu,
            Pane::Audio => &mut self.audio,
            Pane::Clp => &mut self.clp,
            Pane::Wrk => &mut self.wrk,
            Pane::Pic => &mut self.pic,
            Pane::Mus => &mut self.mus,
        })
    }

    /// The tool shown, to be asked about.
    pub fn shown_tool(&self) -> Option<&dyn Tool> {
        Some(match self.shown {
            Pane::Apps | Pane::Menu | Pane::Top => return None,
            Pane::Net => &self.net,
            Pane::Blu => &self.blu,
            Pane::Audio => &self.audio,
            Pane::Clp => &self.clp,
            Pane::Wrk => &self.wrk,
            Pane::Pic => &self.pic,
            Pane::Mus => &self.mus,
        })
    }
}

/// Does what leaves the hub. The widgets are the hub's own and are nothing here.
pub fn perform(action: Action) {
    match action {
        Action::Screen => apps::run("desk-screenshot"),
        // The compositor starts the lock itself; under another one, the lock client asks for it.
        Action::Lock => {
            if !lock_by_compositor() {
                apps::run("desk-lock");
            }
        }
        // Ending the session is what every login manager waits for, whatever the compositor is; `loginctl` does it
        // with systemd's logind and with elogind.
        Action::Logout => apps::run(r#"loginctl terminate-session "$XDG_SESSION_ID""#),
        // With systemd these are `systemctl`'s, and its `loginctl` has neither; elogind's `loginctl` has both.
        Action::Reboot => apps::run("systemctl reboot || loginctl reboot"),
        Action::Shut => apps::run("systemctl poweroff || loginctl poweroff"),
        Action::Top
        | Action::Net
        | Action::Blu
        | Action::Audio
        | Action::Clp
        | Action::Wrk
        | Action::Pic
        | Action::Mus => {}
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
