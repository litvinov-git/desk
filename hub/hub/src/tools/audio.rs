//! Sound output: `deskkit::outputs` over `crate::audio`.

use deskkit::{
    keys::Keymap,
    mini::Sound,
    nav::Direction,
    outputs::{Act, Output, Outputs},
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Header, Place, Tool};
use crate::audio::Picker;

#[derive(Default)]
pub struct Audio {
    pub widget: Outputs,
    live: Option<Context>,
    picker: Option<Picker>,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

impl Audio {
    fn ask(&mut self, act: Act) {
        let Some(picker) = &self.picker else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        match act {
            Act::Set(name) => picker.set_default(&name, false),
            Act::SetInput(name) => picker.set_default(&name, true),
        }
    }
}

impl Tool for Audio {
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
        self.widget.event(event, keys)
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let act = self.widget.show(ui, p.rect, p.scale, p.unit, p.keys, p.focused, p.pointed, p.help);
        if let Some(act) = act {
            self.ask(act);
        }
    }
}
