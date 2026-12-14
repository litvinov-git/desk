//! Wi-Fi: `deskkit::networks` over `crate::net`.

use deskkit::{
    keys::Keymap,
    nav::Direction,
    networks::{Act, Networks},
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Place, Tool};
use crate::net::Picker;

#[derive(Default)]
pub struct Net {
    pub widget: Networks,
    live: Option<Context>,
    picker: Option<Picker>,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

impl Net {
    fn ask(&mut self, act: Act) {
        let Some(picker) = &self.picker else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        picker.ask(act);
    }
}

impl Tool for Net {
    fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    fn open(&mut self) {
        self.widget = Networks::default();
        self.picker = self.live.clone().map(|ctx| Picker::new(move || ctx.request_repaint()));
        self.ask(Act::Rescan);
    }

    fn close(&mut self) {
        self.picker = None;
        self.widget = Networks::default();
    }

    fn update(&mut self) {
        for event in self.picker.iter().flat_map(Picker::take) {
            self.widget.got(event);
        }
    }

    fn prompt(&self) -> &Prompt {
        self.widget.shown_prompt()
    }

    fn captures(&self) -> bool {
        self.widget.typing()
    }

    fn at_rest(&self) -> bool {
        self.widget.at_rest()
    }

    fn leave(&mut self) {
        self.widget.leave();
    }

    fn panel(&mut self, way: Direction) -> bool {
        self.widget.panel(way)
    }

    fn event(&mut self, event: &Event, keys: &Keymap) -> bool {
        let (act, help) = self.widget.event(event, keys);
        if let Some(act) = act {
            self.ask(act);
        }
        help
    }

    fn info(&self) -> Vec<(String, String)> {
        self.widget.info()
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let act = self.widget.show(ui, p.rect, p.scale, p.unit, p.keys, p.focused, p.pointed, p.help);
        if let Some(act) = act {
            self.ask(act);
        }
    }
}
