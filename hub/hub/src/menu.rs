//! What takes the apps' place when Space is pressed: the menu of the hub's own widgets and actions, and the widgets it
//! shows (`tools`; the processes are the hub's own `Tasks`). And what is done outside for the actions: the screenshot,
//! the lock, the logout and the power.

use std::time::Duration;

use deskkit::actions::{ACTIONS, Action, Menu, Opening};
use egui::Context;
use protocol::Command;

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
    Aud,
    Clp,
    Wrk,
    Pic,
    Mus,
}

/// The menu's widgets and what has the apps' place for each. A new one is also a field of `Panes`, in `tool_of` and in
/// `shown_tool`, unless it is the hub's own.
const WIDGETS: [(Action, Pane); 8] = [
    (Action::Top, Pane::Top),
    (Action::Net, Pane::Net),
    (Action::Blu, Pane::Blu),
    (Action::Aud, Pane::Aud),
    (Action::Clp, Pane::Clp),
    (Action::Wrk, Pane::Wrk),
    (Action::Pic, Pane::Pic),
    (Action::Mus, Pane::Mus),
];

impl Pane {
    /// The widget an action shows; none for one that is done outside.
    pub fn of(action: Action) -> Option<Pane> {
        WIDGETS.iter().find(|w| w.0 == action).map(|w| w.1)
    }

    /// The pane called `name`: the apps, the menu, or a widget by the menu's name for it.
    pub fn named(name: &str) -> Option<Pane> {
        match name {
            "apps" => Some(Pane::Apps),
            "menu" => Some(Pane::Menu),
            _ => ACTIONS.iter().find(|a| a.1 == name).and_then(|a| Pane::of(a.0)),
        }
    }
}

#[derive(Default)]
pub struct Panes {
    pub shown: Pane,
    pub menu: Menu,
    /// How typing in the menu opens an action.
    opening: Opening,
    pub net: tools::net::Net,
    pub blu: tools::blu::Blu,
    pub aud: tools::aud::Aud,
    pub clp: tools::clp::Clp,
    pub wrk: tools::wrk::Wrk,
    pub pic: tools::pic::Pic,
    pub mus: tools::mus::Mus,
}

impl Panes {
    /// Lets the tools run their programs and threads: only on the hub that runs.
    /// Without `clipboard`, the clipboard's history is left alone: it is watched once in the process.
    pub fn go_live(&mut self, ctx: &Context, clipboard: bool) {
        for (_, pane) in WIDGETS {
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
            Pane::Aud => &mut self.aud,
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
            Pane::Aud => &self.aud,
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
            if protocol::client::ask::<()>(Command::Lock, Duration::from_secs(2)).is_none() {
                apps::run("desk-lock");
            }
        }
        // Ending the session is what every login manager waits for, whatever the compositor is; `loginctl` does it
        // with systemd's logind and with elogind.
        Action::Logout => apps::run(r#"loginctl terminate-session "$XDG_SESSION_ID""#),
        // With systemd these are `systemctl`'s, and its `loginctl` has neither; elogind's `loginctl` has both.
        Action::Reboot => apps::run("systemctl reboot || loginctl reboot"),
        Action::Shut => apps::run("systemctl poweroff || loginctl poweroff"),
        // The widgets.
        _ => {}
    }
}
