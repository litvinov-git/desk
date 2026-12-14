//! The wallpapers in the apps' place: a grid of pictures, searched by name, the one in use marked; Enter or a click
//! makes the highlighted one the wallpaper. This module asks ([`Act`]); the app does it and tells what came of it
//! ([`Pictures::got`]). Only the tiles in view ask for their pictures ([`Pictures::show`]'s `thumbnail`).

use std::path::{Path, PathBuf};

use crate::{
    grid,
    hub::{self, At, Doing, Pen},
    image::Picture,
    input, items,
    keys::Keymap,
    nav::{Direction, Nav},
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    theme::oled,
};
use egui::{Event as Input, Key, Rect, TextureHandle, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The smallest a tile's picture is wide, and its height to its width.
const TILE: f32 = 150.0;
const SHAPE: f32 = 0.625;

/// A picture that can be the wallpaper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// Its path within the directory, without the extension.
    pub name: String,
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The directory's pictures by name, the directory as it is to be shown, and which file is the wallpaper.
    Listed { pictures: Vec<Item>, folder: String, current: Option<PathBuf> },
    /// The picture is being made the wallpaper.
    Busy,
    /// This file is the wallpaper now; `note` says what of it is not as asked (an app with a wallpaper of its own).
    Done { current: PathBuf, note: Option<String> },
    /// What was asked failed: one line to show.
    Failed(String),
    /// Something to know about the config: one line to show.
    Note(String),
}

/// What is to be done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Make this file the wallpaper.
    Set(PathBuf),
}

/// The grid and its state.
pub struct Pictures {
    pub prompt: Prompt,
    pictures: Vec<Item>,
    folder: String,
    current: Option<PathBuf>,
    /// The list is on its way.
    listing: bool,
    busy: bool,
    /// What went wrong, until the next key.
    error: Option<String>,
    /// What is to be known, until another takes its place.
    note: Option<String>,
    /// The highlight is still to be put on the wallpaper in use.
    arriving: bool,
    /// The directory shown, as a place among `folders` with all of them before it.
    shown: usize,
}

impl Default for Pictures {
    /// The search open, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        Self {
            prompt,
            pictures: Vec::new(),
            folder: String::new(),
            current: None,
            listing: true,
            busy: false,
            error: None,
            note: None,
            arriving: false,
            shown: 0,
        }
    }
}

impl Pictures {
    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed { pictures, folder, current } => {
                (self.pictures, self.folder, self.current) = (pictures, folder, current);
                self.listing = false;
                self.arriving = true;
            }
            Event::Busy => self.busy = true,
            Event::Done { current, note } => {
                (self.current, self.busy, self.note) = (Some(current), false, note);
            }
            Event::Failed(error) => {
                (self.busy, self.listing) = (false, false);
                self.error = Some(error);
            }
            Event::Note(note) => self.note = Some(note),
        }
    }

    /// How many pictures there are, and the name of the one in use.
    pub fn summary(&self) -> (usize, Option<&str>) {
        let current = self.pictures.iter().find(|p| Some(&p.path) == self.current.as_ref());
        (self.pictures.len(), current.map(|p| p.name.as_str()))
    }

    /// The directories under the wallpapers' own that hold pictures, in order.
    pub fn folders(&self) -> Vec<&str> {
        let mut folders: Vec<&str> = self.pictures.iter().filter_map(|p| folder_of(&p.name)).collect();
        folders.sort_unstable_by_key(|f| f.to_lowercase());
        folders.dedup();
        folders
    }

    /// The directory shown alone, if one is.
    fn only(&self) -> Option<&str> {
        self.shown.checked_sub(1).and_then(|at| self.folders().get(at).copied())
    }

    /// Shows the directory at `at` alone, or all of them at 0.
    fn show_folder(&mut self, at: usize) {
        if at != self.shown {
            self.shown = at;
            (self.prompt.selected, self.prompt.top, self.arriving) = (0, true, true);
        }
    }

    /// Shift with a motion: the directory before or after. Says whether there is any to go to.
    pub fn panel(&mut self, way: Direction) -> bool {
        let count = self.folders().len() + 1;
        if count == 1 {
            return false;
        }
        let step = if way.is_backward() { count - 1 } else { 1 };
        self.show_folder((self.shown + step) % count);
        true
    }

    /// The pictures listed, as positions in the list: all of those of the directory shown, or the search's matches among
    /// them, best first.
    pub fn listed(&self) -> Vec<usize> {
        let only = self.only();
        let within = |name: &str| only.is_none_or(|folder| folder_of(name) == Some(folder));
        let all: Vec<usize> = (0..self.pictures.len()).filter(|&i| within(&self.pictures[i].name)).collect();
        if !self.prompt.searching() {
            return all;
        }
        let found = fuzzy(all.iter().map(|&i| self.pictures[i].name.as_str()), &self.prompt.query);
        found.into_iter().map(|at| all[at]).collect()
    }

    /// A key while the grid has the focus. Says whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> bool {
        if matches!(event, Input::Key { pressed: true, .. }) {
            self.error = None;
        }
        // One grid, with no other use for left and right: they move in it even while typing.
        let sideways = [(Key::ArrowLeft, Direction::Left), (Key::ArrowRight, Direction::Right)];
        if let Some((_, way)) = sideways.into_iter().find(|&(key, _)| input::plain(event, key)) {
            self.prompt.bring_back();
            self.prompt.go(Nav::Move(way));
            return false;
        }
        match hub::unsorted_event(keys, event, &mut self.prompt) {
            Listed::Help => true,
            Listed::Done | Listed::Sort(_) | Listed::Options => false,
        }
    }

    /// Enter or a click on a picture.
    fn pick(&mut self, at: usize) -> Option<Act> {
        let picture = self.pictures.get(at)?;
        if self.busy || Some(&picture.path) == self.current.as_ref() {
            return None;
        }
        Some(Act::Set(picture.path.clone()))
    }

    /// Draws the card in `rect`; `thumbnail` gives a picture's small copy once it has one. Returns what Enter or a
    /// click asks for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        scale: f32,
        unit: f32,
        keys: &Keymap,
        focused: bool,
        pointed: bool,
        help: bool,
        mut thumbnail: impl FnMut(&Path) -> Option<TextureHandle>,
    ) -> Option<Act> {
        let doing = Doing::of(&self.prompt, focused, help);
        let typed = focused && self.prompt.takes_text();
        let hint = match self.pictures.len() {
            n if n > 0 && !self.listing => format!("Search {n} pictures in {}…", self.folder),
            _ => "Search pictures…".to_string(),
        };
        let prompt = &mut self.prompt;
        let room = hub::card(ui, rect, scale, doing, typed, true, keys, |ui, room, font| {
            prompt.search_box(ui, "pictures", room, font, &hint, focused);
        });
        let pen = Pen::new(ui, scale);
        let (says, color) = match (&self.error, &self.note) {
            (Some(error), _) => (error.as_str(), ui.visuals().error_fg_color),
            _ if self.busy => ("Setting…", oled::INK),
            (None, Some(note)) => (note.as_str(), oled::INK),
            _ if self.listing => ("Listing…", oled::DIM),
            _ => ("Picture", oled::DIM),
        };
        let folders: Vec<String> = self.folders().iter().map(|f| f.to_string()).collect();
        // The directories take the head's line while there is nothing to say.
        if folders.is_empty() || self.error.is_some() || self.note.is_some() || self.busy {
            let at = pos2(rect.left() + 29.0 * scale, hub::head_line(rect, scale));
            pen.text(at, At::Left, says, 12.0, Weight::Regular, color, rect.width() - 46.0 * scale);
        } else if let Some(at) = chips(ui, &pen, rect, scale, &folders, self.shown) {
            self.show_folder(at);
            ui.ctx().request_repaint();
        }

        let listed = self.listed();
        // On the first list the highlight starts on the wallpaper in use.
        if std::mem::take(&mut self.arriving)
            && !self.prompt.searching()
            && let Some(at) = listed.iter().position(|&i| Some(&self.pictures[i].path) == self.current.as_ref())
        {
            (self.prompt.selected, self.prompt.top, self.prompt.reveal) = (at, false, true);
        }
        if listed.is_empty() && !self.listing {
            let none = if self.prompt.searching() {
                "Nothing found".to_string()
            } else {
                format!("No jpg or png pictures in {}", self.folder)
            };
            let at = room.min + vec2(12.0, 18.0) * scale;
            pen.text(at, At::Left, &none, 14.0, Weight::Regular, oled::DIM, room.width() - 24.0 * scale);
        }
        let mut area = hub::list_ui(ui, room, "pictures");
        area.style_mut().text_styles.values_mut().for_each(|font| font.size = 13.0 * unit);
        // A tile still without its picture shows on the black ground.
        area.visuals_mut().faint_bg_color = oled::RAISE;
        let gap = vec2(10.0, 8.0) * unit;
        area.spacing_mut().item_spacing = gap;
        let opts = grid::Opts { min_side: TILE * unit, aspect: SHAPE, text_h: 44.0 * unit };
        let lit = focused && self.prompt.item;
        let pictures = &self.pictures;
        let current = self.current.as_deref();
        // In one directory its name says nothing on every tile.
        let cut = self.only().map_or(0, |folder| folder.len() + 1);
        let picked = items::grid(&mut area, &mut self.prompt, lit, pointed, listed.len(), &opts, |ui, i, fit, lit| {
            let picture = &pictures[listed[i]];
            let in_use = if Some(picture.path.as_path()) == current { "in use" } else { "" };
            let texture = thumbnail(&picture.path);
            grid::cell(ui, fit, lit, Picture::from(texture.as_ref()), &picture.name[cut..], in_use)
        });
        picked.and_then(|at| listed.get(at)).copied().and_then(|i| self.pick(i))
    }
}

/// The directory part of a picture's name; `None` for one that is in the wallpapers' own.
fn folder_of(name: &str) -> Option<&str> {
    name.rsplit_once('/').map(|(folder, _)| folder)
}

/// "All" and the directories as chips on the head's line, the one shown filled. Where they do not fit, the first ones
/// give way to it. Returns the place of one that was clicked.
fn chips(ui: &mut Ui, pen: &Pen, card: Rect, unit: f32, folders: &[String], shown: usize) -> Option<usize> {
    let names: Vec<&str> = std::iter::once("All").chain(folders.iter().map(String::as_str)).collect();
    let wide: Vec<f32> = names
        .iter()
        .map(|name| {
            let font = pen.font(13.0, Weight::SemiBold);
            pen.painter.layout_no_wrap((*name).into(), font, oled::INK).size().x + 36.0 * unit
        })
        .collect();
    let room = card.width() - 34.0 * unit;
    let mut first = 0;
    while first < shown && wide[first..=shown].iter().sum::<f32>() > room {
        first += 1;
    }
    let mut x = card.left() + 17.0 * unit;
    let mut picked = None;
    for (at, name) in names.iter().enumerate().skip(first) {
        if x + wide[at] - 8.0 * unit > card.right() - 17.0 * unit {
            break;
        }
        let y = hub::head_line(card, unit) - 2.0 * unit;
        let (clicked, width) = hub::chip(ui, pen, pos2(x, y), name, name, None, at == shown);
        x += width + 8.0 * unit;
        if clicked {
            picked = Some(at);
        }
    }
    picked
}

/// The head's line for apps whose own config keeps another wallpaper than the desktop's, `files` being those configs.
pub fn overridden(files: &[&str]) -> Option<String> {
    let (first, rest) = files.split_first()?;
    let mut names = (*first).to_string();
    for name in rest {
        names.push_str(", ");
        names.push_str(name);
    }
    let has = if rest.is_empty() { "has a wallpaper of its own, which stays" } else { "keep wallpapers of their own" };
    Some(format!("{names} {has}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> Item {
        Item { path: format!("/w/{name}.jpg").into(), name: name.into() }
    }

    fn listed() -> Pictures {
        let mut pictures = Pictures::default();
        let all = ["Dark/leaves", "Dark/rock", "sea"].map(item).to_vec();
        pictures.got(Event::Listed { pictures: all, folder: "~/w".into(), current: Some("/w/Dark/rock.jpg".into()) });
        pictures
    }

    fn key(key: Key) -> Input {
        Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }
    }

    /// The keys, then a frame as the hub draws it.
    fn frame(ctx: &egui::Context, pictures: &mut Pictures, events: Vec<Input>) -> Option<Act> {
        let keys = Keymap::default();
        for event in &events {
            pictures.event(event, &keys);
        }
        let mut act = None;
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 400.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            act = pictures.show(ui, screen, 1.0, 1.0, &keys, true, false, false, |_| None);
        });
        output.textures_delta.clear();
        act
    }

    #[test]
    fn the_highlight_starts_on_the_one_in_use_and_enter_sets_another() {
        let (ctx, mut pictures) = (egui::Context::default(), listed());
        frame(&ctx, &mut pictures, Vec::new());
        assert_eq!(pictures.prompt.selected, 1);
        assert_eq!(frame(&ctx, &mut pictures, vec![key(Key::Enter)]), None, "it is the wallpaper already");
        let act = frame(&ctx, &mut pictures, vec![key(Key::ArrowRight), key(Key::Enter)]);
        assert_eq!(act, Some(Act::Set("/w/sea.jpg".into())));
        // Nothing else is begun while that is being done.
        pictures.got(Event::Busy);
        assert_eq!(frame(&ctx, &mut pictures, vec![key(Key::ArrowLeft), key(Key::ArrowLeft), key(Key::Enter)]), None);
        pictures.got(Event::Done { current: "/w/sea.jpg".into(), note: None });
        assert_eq!(pictures.summary(), (3, Some("sea")));
    }

    #[test]
    fn the_search_is_by_name() {
        let mut pictures = listed();
        pictures.prompt.query = "rock".into();
        assert_eq!(pictures.listed(), [1]);
    }

    #[test]
    fn the_overrides_are_named() {
        assert_eq!(overridden(&[]), None);
        assert_eq!(overridden(&["lock.toml"]).unwrap(), "lock.toml has a wallpaper of its own, which stays");
        assert_eq!(overridden(&["hub.toml", "lock.toml"]).unwrap(), "hub.toml, lock.toml keep wallpapers of their own");
    }
}
