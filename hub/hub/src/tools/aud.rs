//! The sound's quick settings: `deskkit::outputs` over `crate::audio`.

use deskkit::{
    keys::Keymap,
    mini::Sound,
    nav::Direction,
    outputs::{Act, Change, Output, Outputs},
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Header, Place, Tool};
use crate::audio::Picker;

#[derive(Default)]
pub struct Aud {
    pub widget: Outputs,
    live: Option<Context>,
    picker: Option<Picker>,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

impl Aud {
    /// The header's sliders and buttons: a change of the default output, or `input`.
    pub fn turn(&mut self, input: bool, change: Change) {
        if let Some(act) = self.widget.turn(input, change) {
            self.ask(act);
        }
    }

    fn ask(&mut self, act: Act) {
        let Some(picker) = &self.picker else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        match act {
            Act::Set(name) => picker.set_default(&name, false),
            Act::SetInput(name) => picker.set_default(&name, true),
            Act::Change { name, input, change: Change::Level(level) } => picker.set_volume(&name, input, level),
            Act::Change { name, input, change: Change::Mute } => picker.mute(&name, input),
        }
    }
}

impl Tool for Aud {
    fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    fn open(&mut self) {
        self.widget = Outputs::default();
        self.picker = self.live.clone().map(|ctx| Picker::new(move || ctx.request_repaint()));
        if let Some(picker) = &self.picker {
            picker.list();
        }
    }

    fn close(&mut self) {
        self.picker = None;
        self.widget = Outputs::default();
    }

    fn update(&mut self) {
        for event in self.picker.iter().flat_map(Picker::take) {
            self.widget.got(event);
        }
    }

    fn sample(&mut self) {
        if let Some(picker) = &self.picker {
            picker.list();
        }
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
        let act = self.widget.show(ui, p.rect, p.scale, p.unit, p.keys, p.focused, p.pointed, p.help);
        if let Some(act) = act {
            self.ask(act);
        }
    }
}
