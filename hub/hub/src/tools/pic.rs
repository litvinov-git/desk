//! Wallpaper: `deskkit::pictures` over `crate::wallpapers`, with the small pictures of the tiles in view.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use deskkit::{
    hub::Place,
    keys::Keymap,
    nav::Direction,
    pictures::{Act, Pictures},
    prompt::Prompt,
};
use egui::{Context, Event, TextureHandle, TextureOptions, Ui};

use super::{Header, Link, Tool, wake};
use crate::wallpapers::{Got, Picker};

/// How many small pictures are kept as textures: more than any screen shows at once.
const KEPT: usize = 64;

#[derive(Default)]
pub struct Pic {
    pub widget: Pictures,
    pub link: Link<Picker, Act>,
    thumbnails: Thumbnails,
}

/// The textures of the tiles that were drawn last.
#[derive(Default)]
struct Thumbnails {
    /// Each with the frame it was last drawn in.
    textures: HashMap<PathBuf, (TextureHandle, u64)>,
    /// Asked for, and not come.
    asked: HashSet<PathBuf>,
    frame: u64,
}

impl Thumbnails {
    fn get(&mut self, picker: Option<&Picker>, path: &Path) -> Option<TextureHandle> {
        if let Some((texture, drawn)) = self.textures.get_mut(path) {
            *drawn = self.frame;
            return Some(texture.clone());
        }
        if !self.asked.contains(path)
            && let Some(picker) = picker
        {
            self.asked.insert(path.to_path_buf());
            picker.load(path);
        }
        None
    }

    fn keep(&mut self, path: PathBuf, texture: TextureHandle) {
        self.textures.insert(path, (texture, self.frame));
        while self.textures.len() > KEPT {
            let Some(oldest) = self.textures.iter().min_by_key(|(_, t)| t.1).map(|(path, _)| path.clone()) else {
                break;
            };
            self.textures.remove(&oldest);
            self.asked.remove(&oldest);
        }
    }
}

impl Tool for Pic {
    fn go_live(&mut self, ctx: &Context) {
        self.link.go_live(ctx);
    }

    fn open(&mut self) {
        self.widget = Pictures::default();
        self.thumbnails = Thumbnails::default();
        self.link.open(|ctx| Picker::new(wake(ctx)));
    }

    fn close(&mut self) {
        self.link.close();
        self.widget = Pictures::default();
        self.thumbnails = Thumbnails::default();
    }

    fn update(&mut self) {
        let Some(ctx) = self.link.ctx() else { return };
        for got in self.link.backend.iter().flat_map(Picker::take) {
            match got {
                Got::Pictures(event) => self.widget.got(event),
                // Asked for again when its tile is next drawn.
                Got::Made(path) => {
                    self.thumbnails.asked.remove(&path);
                }
                Got::Small(path, image) => {
                    let texture = ctx.load_texture("thumbnail", image, TextureOptions::LINEAR);
                    self.thumbnails.keep(path, texture);
                }
            }
        }
    }

    fn prompt(&self) -> &Prompt {
        &self.widget.prompt
    }

    fn panel(&mut self, way: Direction) -> bool {
        self.widget.panel(way)
    }

    fn event(&mut self, event: &Event, keys: &Keymap) -> bool {
        self.widget.event(event, keys)
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        self.thumbnails.frame += 1;
        let (thumbnails, picker) = (&mut self.thumbnails, self.link.backend.as_ref());
        let act = self.widget.show(ui, p, |path| thumbnails.get(picker, path));
        if let Some(act) = act {
            self.link.ask(act, Picker::ask);
        }
    }

    fn header(&self) -> Header {
        Header::Bare
    }
}

#[cfg(test)]
mod tests {
    use deskkit::pictures::{Event as Got, Item};

    use super::*;

    #[test]
    fn nothing_runs_until_the_hub_does_and_what_is_picked_is_noted() {
        let mut pic = Pic::default();
        pic.open();
        assert!(pic.link.backend.is_none());
        let item = Item { path: "/w/a.png".into(), name: "a".into() };
        pic.widget.got(Got::Listed { pictures: vec![item], folder: "~/w".into(), current: Some("/w/a.png".into()) });
        pic.link.ask(Act::Set("/w/a.png".into()), Picker::ask);
        assert_eq!(pic.link.sent, [Act::Set("/w/a.png".into())]);
    }
}
