//! The clipboard's history: `deskkit::clips` over `crate::clips`, which watches from the moment the hub runs.

use deskkit::{
    clips::{Act, Clips},
    keys::Keymap,
    prompt::Prompt,
};
use egui::{Context, Event, Ui};

use super::{Place, Tool};
use crate::clips::Watcher;

#[derive(Default)]
pub struct Clp {
    pub widget: Clips,
    watcher: Option<Watcher>,
    /// An entry was taken: the visit is over.
    taken: bool,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

impl Clp {
    fn ask(&mut self, act: Act) {
        self.taken |= matches!(act, Act::Take(_));
        let Some(watcher) = &self.watcher else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        match act {
            Act::Take(id) => watcher.take(id),
            Act::Delete(id) => watcher.delete(id),
            Act::Clear => watcher.clear(),
        }
    }
}

impl Tool for Clp {
    fn go_live(&mut self, ctx: &Context) {
        let ctx = ctx.clone();
        match Watcher::start(move || ctx.request_repaint()) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(err) => eprintln!("hub: the clipboard: {err}"),
        }
    }

    fn open(&mut self) {
        self.widget = Clips::default();
        self.taken = false;
        if let Some(watcher) = &self.watcher {
            watcher.open();
        }
    }

    fn close(&mut self) {
        // The widget holds texts and textures.
        self.widget = Clips::default();
        if let Some(watcher) = &self.watcher {
            watcher.close();
        }
    }

    fn update(&mut self) {
        if let Some(event) = self.watcher.as_ref().and_then(Watcher::take_event) {
            self.widget.got(event);
        }
    }

    fn prompt(&self) -> &Prompt {
        &self.widget.prompt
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

    fn done(&mut self) -> bool {
        std::mem::take(&mut self.taken)
    }

    fn info(&self) -> Vec<(String, String)> {
        // Only how many: what is copied is not for a glance.
        let count = self.watcher.as_ref().map(Watcher::count);
        count.map(|n| ("Clips".to_string(), n.to_string())).into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use deskkit::clips::{Clip, Event as Listed};
    use egui::{Key, Modifiers};

    use super::*;

    #[test]
    fn taking_an_entry_ends_the_visit_and_deleting_does_not() {
        let mut clp = Clp::default();
        clp.open();
        clp.widget.got(Listed::Listed(vec![Clip::text(7, "one".into()), Clip::text(8, "two".into())]));
        let ctx = Context::default();
        let press =
            |key| Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let frame = |clp: &mut Clp, events: Vec<Event>| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                for event in &events {
                    clp.event(event, &Keymap::default());
                }
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 400.0));
                let keys = Keymap::default();
                let place =
                    Place { rect, scale: 1.0, unit: 1.0, keys: &keys, focused: true, pointed: false, help: false };
                clp.show(ui, place);
            });
            output.textures_delta.clear();
        };
        frame(&mut clp, vec![press(Key::Delete)]);
        assert!(!clp.done());
        frame(&mut clp, vec![press(Key::Enter)]);
        assert!(clp.done() && !clp.done());
        assert_eq!(clp.sent, [Act::Delete(7), Act::Take(8)]);
    }
}
