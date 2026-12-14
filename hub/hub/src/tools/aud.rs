//! The sound's quick settings: `deskkit::outputs` over `crate::audio`.

use deskkit::{
    hub::Place,
    keys::Keymap,
    mini::Sound,
    nav::Direction,
    outputs::{Act, Change, Output, Outputs},
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Header, Link, Tool, wake};
use crate::audio::Picker;

#[derive(Default)]
pub struct Aud {
    pub widget: Outputs,
    pub link: Link<Picker, Act>,
}

impl Aud {
    /// The header's sliders and buttons: a change of the default output, or `input`.
    pub fn turn(&mut self, input: bool, change: Change) {
        if let Some(act) = self.widget.turn(input, change) {
            self.ask(act);
        }
    }

    fn ask(&mut self, act: Act) {
        self.link.ask(act, |picker, act| match act {
            Act::Set(name) => picker.set_default(&name, false),
            Act::SetInput(name) => picker.set_default(&name, true),
            Act::Profile { card, profile } => picker.set_profile(&card, &profile),
            Act::Change { name, input, change: Change::Level(level) } => picker.set_volume(&name, input, level),
            Act::Change { name, input, change: Change::Mute } => picker.mute(&name, input),
        });
    }

    fn list(&self) {
        if let Some(picker) = &self.link.backend {
            picker.list();
        }
    }
}

impl Tool for Aud {
    fn go_live(&mut self, ctx: &Context) {
        self.link.go_live(ctx);
    }

    fn open(&mut self) {
        self.widget = Outputs::default();
        self.link.open(|ctx| Picker::new(wake(ctx)));
        self.list();
    }

    fn close(&mut self) {
        self.link.close();
        self.widget = Outputs::default();
    }

    fn update(&mut self) {
        for event in self.link.backend.iter().flat_map(Picker::take) {
            self.widget.got(event);
        }
    }

    fn sample(&mut self) {
        self.list();
    }

    fn panel(&mut self, way: Direction) -> bool {
        self.widget.panel(way)
    }

    fn header(&self) -> Header {
        let (output, input) = self.widget.defaults();
        let sound = |d: &Output| Sound { name: d.description.clone(), level: d.level, muted: d.muted };
        Header::Sound(output.map(sound), input.map(sound))
    }

    fn prompt(&self) -> &Prompt {
        &self.widget.prompt
    }

    fn event(&mut self, event: &Event, keys: &Keymap) -> bool {
        let (act, help) = self.widget.event(event, keys);
        if let Some(act) = act {
            self.ask(act);
        }
        help
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let act = self.widget.show(ui, p);
        if let Some(act) = act {
            self.ask(act);
        }
    }
}
