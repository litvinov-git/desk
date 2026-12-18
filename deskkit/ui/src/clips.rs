//! The clipboard's history in the apps' place: searched, newest first, with the highlighted entry shown whole beside or
//! under the list where there is room. Enter or a click puts an entry back on the clipboard; Delete (or `d`) drops one;
//! `c` (or Shift+Delete) drops all, after being asked. See `docs/clips.md`.
//!
//! This module asks ([`Act`]); the app does it and tells what there is ([`Clips::got`]).

use std::{collections::HashMap, sync::Arc};

use crate::{
    card::{self, Card, Chip, Say},
    hub::{self, Place},
    input,
    keys::Keymap,
    prompt::Prompt,
    routing::Over,
    routing::{self, Listed},
    text, widgets,
};
use egui::{
    Align2, Color32, ColorImage, Event as Input, FontId, Key, Painter, Rect, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use fastframe_fonts::Weight;

const DELETE: char = 'd';
const CLEAR: char = 'c';
const YES: char = 'y';
const NO: char = 'n';
const ROW: f32 = 40.0;
/// How much of a text is searched, in bytes.
const SEARCHED: usize = 64 * 1024;
/// How much of a text the preview lays out, in characters.
const PREVIEWED: usize = 4000;
/// The narrowest list area that has the preview beside the list, and the lowest that has it under the list, in the
/// draft's units.
const BESIDE: f32 = 520.0;
const UNDER: f32 = 520.0;

/// One entry of the history.
#[derive(Clone, Debug)]
pub struct Clip {
    /// The app's name for it, in [`Act`].
    pub id: u64,
    pub body: Body,
}

#[derive(Clone)]
pub enum Body {
    Text {
        text: Arc<str>,
        lines: usize,
    },
    Image {
        /// The picture made small.
        thumb: Arc<ColorImage>,
        /// Its own size in pixels.
        size: [u32; 2],
        /// How long its file is.
        bytes: usize,
    },
}

/// What is copied is private: it is never printed.
impl std::fmt::Debug for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, .. } => write!(f, "Text({} bytes)", text.len()),
            Self::Image { size, .. } => write!(f, "Image({}x{})", size[0], size[1]),
        }
    }
}

impl Clip {
    pub fn text(id: u64, text: Arc<str>) -> Self {
        let lines = text.lines().count();
        Self { id, body: Body::Text { text, lines } }
    }

    pub fn image(id: u64, thumb: Arc<ColorImage>, size: [u32; 2], bytes: usize) -> Self {
        Self { id, body: Body::Image { thumb, size, bytes } }
    }

    /// Whether every word of `words` is in it, as written; a word with a capital asks for that case.
    fn matches(&self, words: &[&str]) -> bool {
        let named;
        let text = match &self.body {
            Body::Text { text, .. } => &text[..text.floor_char_boundary(SEARCHED)],
            Body::Image { size, .. } => {
                named = format!("image {}x{}", size[0], size[1]);
                &named
            }
        };
        let mut lower = None;
        words.iter().all(|word| {
            if word.chars().any(char::is_uppercase) {
                text.contains(word)
            } else {
                lower.get_or_insert_with(|| text.to_lowercase()).contains(word)
            }
        })
    }

    /// What it says on its row, in one line.
    fn line(&self) -> String {
        match &self.body {
            Body::Text { text, .. } => {
                let mut line = String::new();
                for word in text[..text.floor_char_boundary(2000)].split_whitespace() {
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(word);
                    if line.len() > 300 {
                        break;
                    }
                }
                line
            }
            Body::Image { .. } => "Image".into(),
        }
    }

    /// How big it is: said on the row (nothing for a short line of text) and under the preview.
    fn about(&self, whole: bool) -> String {
        match &self.body {
            Body::Text { text, lines } => match (*lines > 1, text.len() >= 1024) {
                _ if whole => {
                    let s = if *lines == 1 { "line" } else { "lines" };
                    format!("{lines} {s}, {}", text::size(text.len() as u64))
                }
                (true, _) => format!("{lines} lines"),
                (false, true) => text::size(text.len() as u64),
                (false, false) => String::new(),
            },
            Body::Image { size, bytes, .. } if whole => {
                format!("{}×{}, {}", size[0], size[1], text::size(*bytes as u64))
            }
            Body::Image { size, .. } => format!("{}×{}", size[0], size[1]),
        }
    }
}

/// What the app reports.
#[derive(Clone, Debug)]
pub enum Event {
    /// The history, newest first.
    Listed(Vec<Clip>),
    /// Nothing is recorded: one line to say why.
    Off(String),
}

/// What is to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Put this entry back on the clipboard.
    Take(u64),
    Delete(u64),
    /// Drop the whole history.
    Clear,
}

/// The list and its state.
pub struct Clips {
    pub prompt: Prompt,
    clips: Vec<Clip>,
    /// The first list is on its way.
    listing: bool,
    off: Option<String>,
    /// Whether to drop everything is being asked.
    clearing: bool,
    /// The entry the highlight was put on.
    chosen: Option<u64>,
    /// The entries listed, for the query they were found with; `None` after the history changed.
    found: Option<(String, Vec<usize>)>,
    textures: HashMap<u64, TextureHandle>,
}

impl Default for Clips {
    /// The search open, the newest entry highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.type_at_once();
        prompt.top = true;
        Self {
            prompt,
            clips: Vec::new(),
            listing: true,
            off: None,
            clearing: false,
            chosen: None,
            found: None,
            textures: HashMap::new(),
        }
    }
}

impl Clips {
    /// Takes in what the app reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed(clips) => {
                self.textures.retain(|id, _| clips.iter().any(|c| c.id == *id));
                (self.clips, self.listing, self.found) = (clips, false, None);
                self.clearing &= !self.clips.is_empty();
                // The highlight goes with its entry when something new came above it.
                let listed = self.listed();
                self.prompt.keep_on(&mut self.chosen, |&id| listed.iter().position(|&i| self.clips[i].id == id));
            }
            Event::Off(why) => (self.off, self.listing) = (Some(why), false),
        }
    }

    /// The entries listed, as positions in the history: all of them, or the search's matches, newest first.
    pub fn listed(&mut self) -> Vec<usize> {
        let query = if self.prompt.searching() { self.prompt.query.as_str() } else { "" };
        if self.found.as_ref().is_none_or(|(of, _)| of != query) {
            let words: Vec<&str> = query.split_whitespace().collect();
            let found = (0..self.clips.len()).filter(|&i| words.is_empty() || self.clips[i].matches(&words)).collect();
            self.found = Some((query.to_string(), found));
        }
        self.found.as_ref().map_or_else(Vec::new, |(_, found)| found.clone())
    }

    /// Nothing is open over the list: Esc with nothing searched for leaves the list.
    pub fn at_rest(&self) -> bool {
        !self.clearing
    }

    /// Closes what is open over the list, as when the focus leaves.
    pub fn leave(&mut self) {
        if std::mem::take(&mut self.clearing) {
            self.prompt.type_at_once();
        }
    }

    /// The highlighted entry's id.
    fn highlighted(&mut self) -> Option<u64> {
        let at = self.prompt.item.then_some(self.prompt.selected)?;
        let listed = self.listed();
        listed.get(at).map(|&i| self.clips[i].id)
    }

    /// Drops an entry: from the list at once, and the app is asked to.
    pub fn delete(&mut self, id: u64) -> Option<Act> {
        let at = self.clips.iter().position(|c| c.id == id)?;
        self.clips.remove(at);
        self.textures.remove(&id);
        (self.found, self.chosen, self.prompt.reveal) = (None, None, true);
        Some(Act::Delete(id))
    }

    /// Asks whether to drop the whole history.
    pub fn ask_clear(&mut self) {
        if !self.clips.is_empty() {
            // The answer's letters are not typed into the search.
            self.prompt.leave_field();
            self.clearing = true;
        }
    }

    /// The answer to that.
    pub fn answer(&mut self, yes: bool) -> Option<Act> {
        self.leave();
        yes.then(|| {
            self.clips.clear();
            self.textures.clear();
            self.found = None;
            Act::Clear
        })
    }

    /// A key while the list has the focus. Returns what is to be done, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> (Option<Act>, bool) {
        let repeated = matches!(event, Input::Key { repeat: true, .. });
        if self.clearing {
            return match input::typed(event) {
                Some(YES) => (self.answer(true), false),
                Some(NO) => (self.answer(false), false),
                _ => {
                    // Esc or a move goes back to the list.
                    if !matches!(routing::over(keys, event, &self.prompt), Over::Stay) {
                        self.leave();
                    }
                    (None, false)
                }
            };
        }
        if let Input::Key { key: Key::Delete, pressed: true, modifiers, .. } = event {
            if repeated || modifiers.ctrl || modifiers.command || modifiers.alt {
                return (None, false);
            }
            if modifiers.shift {
                self.ask_clear();
                return (None, false);
            }
            let id = self.highlighted();
            return (id.and_then(|id| self.delete(id)), false);
        }
        if !self.prompt.takes_text() && !repeated {
            match input::typed(event) {
                Some(DELETE) => {
                    let id = self.highlighted();
                    return (id.and_then(|id| self.delete(id)), false);
                }
                Some(CLEAR) => {
                    self.ask_clear();
                    return (None, false);
                }
                _ => {}
            }
        }
        let help = hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help;
        (None, help)
    }

    /// Draws the card in `rect`. Returns what Enter or a click asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let hint = hub::search_hint(self.clips.len(), "entry", "entries");
        let mut card = Card { taken: self.clearing, ..Card::new("clips", &hint) }.show(ui, &place, &mut self.prompt);
        // While the search is typed into, letters type: none is underlined.
        let keyed = place.focused && !place.help && !self.prompt.takes_text();
        let mut act = self.head(&mut card.head, keyed);

        let listed = self.listed();
        let room = card.body.max_rect();
        // Nothing listed has nothing to show beside it.
        let (list_room, preview) = if listed.is_empty() { (room, None) } else { split(ui, room) };
        let mut list = hub::list_ui(ui, list_room, "clips list");
        if listed.is_empty() && !self.listing {
            let none = match () {
                () if self.prompt.searching() => "Nothing found",
                () if self.off.is_some() => "No history",
                () => "Nothing copied yet",
            };
            hub::nothing(&mut list, none);
        }
        let (clips, textures) = (&self.clips, &mut self.textures);
        let mut deleted = None;
        let picked = card::list(&mut list, &mut self.prompt, &place, listed.len(), ROW, |ui, i, lit| {
            let clip = &clips[listed[i]];
            let texture = texture(ui, textures, clip);
            let (response, delete) = row(ui, lit, clip, texture.as_ref(), keyed.then_some(DELETE));
            if delete {
                deleted = Some(clip.id);
            }
            response
        });
        // Where the highlight is now, for the next list to keep it there.
        self.chosen = listed.get(self.prompt.selected).map(|&i| self.clips[i].id);
        if let Some(area) = preview
            && let Some(&i) = listed.get(self.prompt.selected)
        {
            let clip = &self.clips[i];
            let texture = texture(ui, &mut self.textures, clip);
            show_preview(ui, area, clip, texture.as_ref());
        }
        if let Some(id) = deleted {
            act = self.delete(id).or(act);
            ui.ctx().request_repaint();
        } else if let Some(&i) = picked.and_then(|at| listed.get(at))
            && !self.clearing
        {
            act = Some(Act::Take(self.clips[i].id));
        }
        act
    }

    /// The line over the list: the question before dropping all, or what the list is and the chip that drops it.
    fn head(&mut self, ui: &mut Ui, keyed: bool) -> Option<Act> {
        if self.clearing {
            let says = match self.clips.len() {
                1 => "Clear the only entry?".to_string(),
                n => format!("Clear all {n} entries?"),
            };
            let yes = card::confirm(ui, &says, ("Yes", Some(YES)), ("No", Some(NO)));
            return yes.and_then(|yes| self.answer(yes));
        }
        let say = match &self.off {
            Some(why) => Say::Error(why),
            None if self.listing => Say::Quiet("Listing…"),
            None => Say::Quiet("Newest first"),
        };
        let clear = [Chip::new((), "Clear").key(keyed.then_some(CLEAR))];
        let clear = if self.clips.is_empty() { &[][..] } else { &clear[..] };
        if card::ends(ui, clear, |ui| say.show(ui)).is_some() {
            self.ask_clear();
            ui.ctx().request_repaint();
        }
        None
    }
}

/// The list's part of `room` and the preview's, if there is room for one.
fn split(ui: &Ui, room: Rect) -> (Rect, Option<Rect>) {
    let gap = 8.0;
    let line = Stroke::new(1.0, widgets::outline(ui));
    if room.height() >= UNDER {
        let y = (room.bottom() - room.height() * 0.38).round();
        ui.painter().hline(room.x_range(), y, line);
        let list = Rect::from_min_max(room.min, pos2(room.right(), y - gap));
        (list, Some(Rect::from_min_max(pos2(room.left(), y + gap), room.max)))
    } else if room.width() >= BESIDE {
        let x = (room.left() + room.width() * 0.56).round();
        ui.painter().vline(x, room.top()..=room.bottom() - gap, line);
        let list = Rect::from_min_max(room.min, pos2(x - gap, room.bottom()));
        (list, Some(Rect::from_min_max(pos2(x + gap, room.top()), room.max)))
    } else {
        (room, None)
    }
}

fn texture(ui: &Ui, textures: &mut HashMap<u64, TextureHandle>, clip: &Clip) -> Option<TextureHandle> {
    let Body::Image { thumb, .. } = &clip.body else { return None };
    let load = || ui.ctx().load_texture("clip", thumb.clone(), TextureOptions::LINEAR);
    Some(textures.entry(clip.id).or_insert_with(load).clone())
}

/// `texture` as large as `area` lets it be, but not larger than it is, at `area`'s left or centre.
fn picture(painter: &Painter, area: Rect, texture: &TextureHandle, centred: bool) {
    let size = texture.resolution_vec2();
    let size = size * (area.width() / size.x).min(area.height() / size.y).min(1.0);
    let at = if centred { area.center() - size / 2.0 } else { pos2(area.left(), area.center().y - size.y / 2.0) };
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), Rect::from_min_size(at, size), uv, Color32::WHITE);
}

/// One entry: its text, or the picture small; how big it is, or on the highlighted one the button that deletes it, with
/// `key` underlined while the key would. Says whether that was clicked.
fn row(
    ui: &mut Ui,
    lit: bool,
    clip: &Clip,
    texture: Option<&TextureHandle>,
    key: Option<char>,
) -> (egui::Response, bool) {
    let mut deleted = false;
    let response = widgets::item(ui, ROW, lit, |row| {
        if lit {
            let key = key.map(|k| k.to_string());
            deleted = widgets::pill(row, "Delete", key.as_deref(), false).clicked();
        } else {
            let about = clip.about(false);
            if !about.is_empty() {
                let dim = widgets::dim(row);
                widgets::label(row, about, 12.0, Weight::Regular, dim);
            }
        }
        widgets::leading(row, |ui| {
            if let Some(texture) = texture {
                let (area, _) = ui.allocate_exact_size(vec2(56.0, ROW - 8.0), Sense::hover());
                picture(ui.painter(), area, texture, false);
            }
            let ink = widgets::ink(ui);
            widgets::label(ui, clip.line(), 14.0, Weight::Regular, ink);
        });
    });
    (response, deleted)
}

/// The highlighted entry whole, as far as `area` holds it, and how big it is at its foot.
fn show_preview(ui: &Ui, area: Rect, clip: &Clip, texture: Option<&TextureHandle>) {
    let painter = ui.painter();
    let (soft, dim) = (widgets::soft(ui), widgets::dim(ui));
    let inner = area.shrink2(vec2(10.0, 2.0));
    let foot = pos2(inner.left(), inner.bottom() - 9.0);
    let about = clip.about(true);
    widgets::text(painter, foot, Align2::LEFT_CENTER, &about, 12.0, Weight::Regular, dim, inner.width());
    let body = Rect::from_min_max(inner.min + vec2(0.0, 6.0), pos2(inner.right(), foot.y - 14.0));
    if body.height() <= 0.0 || body.width() <= 0.0 {
        return;
    }
    match (&clip.body, texture) {
        (Body::Text { text, .. }, _) => {
            let shown: String = text.chars().take(PREVIEWED).filter(|&c| c != '\r').collect();
            let font = FontId::proportional(13.0);
            let line = painter.text(body.min, Align2::LEFT_TOP, "", font.clone(), soft).height();
            let mut job = LayoutJob::simple(shown.replace('\t', "    "), font, soft, body.width());
            job.wrap = TextWrapping {
                max_width: body.width(),
                max_rows: (body.height() / line.max(1.0)).floor().max(1.0) as usize,
                break_anywhere: false,
                ..Default::default()
            };
            let galley = painter.layout_job(job);
            painter.galley(body.min, galley, soft);
        }
        (Body::Image { .. }, Some(texture)) => picture(painter, body, texture, true),
        (Body::Image { .. }, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(texts: &[&str]) -> Clips {
        let mut clips = Clips::default();
        let all = texts.iter().enumerate().map(|(i, t)| Clip::text(i as u64 + 1, (*t).into())).collect();
        clips.got(Event::Listed(all));
        clips
    }

    fn press(clips: &mut Clips, key: Key, modifiers: egui::Modifiers) -> Option<Act> {
        let event = Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        clips.event(&event, &Keymap::default()).0
    }

    #[test]
    fn the_search_takes_pieces_and_keeps_the_newest_first() {
        let mut clips = listed(&["cargo build", "Hello world", "a world of cargo"]);
        clips.prompt.query = "cargo".into();
        assert_eq!(clips.listed(), [0, 2]);
        clips.prompt.query = "world cargo".into();
        assert_eq!(clips.listed(), [2]);
        clips.prompt.query = "hello".into();
        assert_eq!(clips.listed(), [1]);
        // A capital asks for its case, and letters strewn over a text are no match.
        clips.prompt.query = "Cargo".into();
        assert!(clips.listed().is_empty());
        clips.prompt.query = "cgo".into();
        assert!(clips.listed().is_empty());
    }

    #[test]
    fn delete_drops_the_highlighted_one_and_d_only_once_the_search_is_left() {
        let mut clips = listed(&["one", "two", "three"]);
        assert_eq!(press(&mut clips, Key::D, Default::default()), None, "d is typed");
        assert_eq!(press(&mut clips, Key::Delete, Default::default()), Some(Act::Delete(1)));
        clips.prompt.leave_field();
        assert_eq!(press(&mut clips, Key::D, Default::default()), Some(Act::Delete(2)));
        assert_eq!(clips.listed().len(), 1);
    }

    #[test]
    fn everything_is_dropped_only_after_a_yes() {
        let mut clips = listed(&["one", "two"]);
        clips.prompt.leave_field();
        assert_eq!(press(&mut clips, Key::C, Default::default()), None);
        assert!(!clips.at_rest());
        // Neither the key again nor Enter is a yes.
        assert_eq!(press(&mut clips, Key::C, Default::default()), None);
        assert_eq!(press(&mut clips, Key::Enter, Default::default()), None);
        assert_eq!(press(&mut clips, Key::Escape, Default::default()), None);
        assert!(clips.at_rest() && clips.listed().len() == 2);
        assert_eq!(press(&mut clips, Key::Delete, egui::Modifiers::SHIFT), None);
        assert_eq!(press(&mut clips, Key::Y, Default::default()), Some(Act::Clear));
        assert!(clips.listed().is_empty() && clips.at_rest());
    }

    #[test]
    fn the_highlight_stays_on_its_entry_when_another_is_copied() {
        let mut clips = listed(&["one", "two"]);
        clips.prompt.top = false;
        (clips.prompt.selected, clips.chosen) = (1, Some(2));
        let all = [(3, "new"), (1, "one"), (2, "two")].map(|(id, t)| Clip::text(id, t.into()));
        clips.got(Event::Listed(all.into()));
        assert_eq!(clips.prompt.selected, 2);
    }

    #[test]
    fn a_long_text_is_one_line_on_its_row() {
        let clip = Clip::text(1, "  fn main() {\n\tprintln!();\n}\n".into());
        assert_eq!((clip.line(), clip.about(false)), ("fn main() { println!(); }".into(), "3 lines".into()));
    }
}
