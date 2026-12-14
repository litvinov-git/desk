//! Wi-Fi: `deskkit::networks` over `crate::net`.

use deskkit::{
    hub::Place,
    keys::Keymap,
    nav::Direction,
    networks::{Act, Networks},
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Header, Link, Tool, wake};
use crate::net::Picker;

#[derive(Default)]
pub struct Net {
    pub widget: Networks,
    pub link: Link<Picker, Act>,
}

impl Net {
    fn ask(&mut self, act: Act) {
        self.link.ask(act, Picker::ask);
    }
}

impl Tool for Net {
    fn go_live(&mut self, ctx: &Context) {
        self.link.go_live(ctx);
    }

    fn open(&mut self) {
        self.widget = Networks::default();
        self.link.open(|ctx| Picker::new(wake(ctx)));
        self.ask(Act::Rescan);
    }

    fn close(&mut self) {
        self.link.close();
        self.widget = Networks::default();
    }

    fn update(&mut self) {
        for event in self.link.backend.iter().flat_map(Picker::take) {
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

    fn header(&self) -> Header {
        let info = self.widget.info();
        if info.is_empty() { Header::Brief } else { Header::Info(info) }
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let act = self.widget.show(ui, p);
        if let Some(act) = act {
            self.ask(act);
        }
    }
}
