//! Bluetooth: `deskkit::bluetooth` over `crate::blu`.

use deskkit::{
    bluetooth::{Act, Devices},
    keys::Keymap,
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Place, Tool};
use crate::blu::{Backend, Machine};

#[derive(Default)]
pub struct Blu {
    pub widget: Devices,
    live: Option<Context>,
    backend: Option<Backend>,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

impl Blu {
    fn ask(&mut self, act: Act) {
        let Some(backend) = &self.backend else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        backend.ask(act);
    }
}

impl Tool for Blu {
    fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    fn open(&mut self) {
        self.widget = Devices::default();
        // The new one lists at once, and scans for a while.
        self.backend = self.live.clone().map(|ctx| Backend::new(Machine::default(), move || ctx.request_repaint()));
    }

    fn close(&mut self) {
        self.backend = None;
        self.widget = Devices::default();
    }

    fn update(&mut self) {
        for event in self.backend.iter().flat_map(Backend::take) {
            self.widget.got(event);
        }
    }

    fn prompt(&self) -> &Prompt {
        &self.widget.prompt
    }

    fn captures(&self) -> bool {
        self.widget.asking()
    }

    fn at_rest(&self) -> bool {
        self.widget.at_rest()
    }

    fn leave(&mut self) {
        self.widget.leave();
    }

    fn event(&mut self, event: &Event, keys: &Keymap) -> bool {
        let (act, help) = self.widget.event(event, keys);
        if let Some(act) = act {
            self.ask(act);
        }
        help
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let act = self.widget.show(ui, p.rect, p.scale, p.unit, p.keys, p.focused, p.pointed, p.help);
        if let Some(act) = act {
            self.ask(act);
        }
    }

    fn info(&self) -> Vec<(String, String)> {
        self.widget.info()
    }
}
