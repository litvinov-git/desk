//! The components of the player on fake data, each in the states that tend to break a layout: short, long, empty. Add a
//! specimen here and it shows up in the window (`gallery`) and in the screenshots (`gallery --shot NAME`). The ones with
//! a list or a grid have a prompt, so the window's keys (search, sort, move, Enter) work on them as they do in the player.

use crate::fake::{self, Album, Song};
use deskkit::text::fmt_time;
use deskkit::{
    capture, grant, grid,
    hub::{self, Stat},
    items, layout, page,
    playbar::{self, Data},
    prompt::{INVERT, Prompt},
    system::Battery,
    widgets::{Entry, entry, field, guide, list, numbered_row},
};
use egui::{Sense, TextureHandle, Ui};
use fastframe_ui::Input;
use std::collections::HashMap;

/// A named piece to look at.
pub struct Specimen {
    /// What the sidebar and `--shot` call it.
    pub name: &'static str,
    /// Draws it.
    pub show: fn(&mut Ui, &mut State, &Ctx),
    /// The keys' way in, for a specimen with a list or a grid.
    pub keys: Option<Keys>,
}

/// How the window's keys reach a specimen: its prompt, and what a sort letter does.
#[derive(Clone, Copy)]
pub struct Keys {
    /// The prompt of the list or grid.
    pub prompt: fn(&mut State) -> &mut Prompt,
    /// A letter of the sort list.
    pub sort: fn(&mut State, char),
}

/// What the window tells a specimen about this frame.
#[derive(Clone, Copy, Default)]
pub struct Ctx {
    /// The specimen has the keys and a highlighted item: its highlight is drawn.
    pub focused: bool,
    /// The pointer moved or clicked: it may take the highlight.
    pub pointed: bool,
}

/// What the specimens need to be interactive: fake data and the state of each.
pub struct State {
    /// The text of the plain search field specimen.
    pub query: String,
    /// The entry of the sort guide specimen that was clicked.
    pub sort: usize,
    /// The hub's search, sort and highlight, and whether its apps are inverted.
    pub apps: Prompt,
    apps_reverse: bool,
    /// The plain field takes the keyboard on its first frame.
    pub focus: bool,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
    pub grid: Prompt,
    pub queue: Prompt,
    /// The grid's order: 0 artist, 1 title, 2 year; and whether it is inverted.
    grid_sort: usize,
    grid_reverse: bool,
    /// The queue was inverted or shuffled since it was in number order.
    queue_inverted: bool,
    queue_random: bool,
    /// The song playing, in `songs`, and the album last played from the grid.
    pub playing: usize,
    pub played_album: usize,
    /// The playbar's state and the fake player behind it.
    pub bar: playbar::State,
    pub elapsed: f32,
    pub paused: bool,
    covers: HashMap<u64, TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        let on = Prompt::lit;
        Self {
            query: String::new(),
            apps: {
                // As the hub opens: the search being typed.
                let mut apps = on();
                apps.open_search();
                apps
            },
            apps_reverse: false,
            sort: 0,
            focus: false,
            albums: fake::albums(),
            songs: fake::songs(),
            grid: on(),
            queue: on(),
            grid_sort: 0,
            grid_reverse: false,
            queue_inverted: false,
            queue_random: false,
            playing: 2,
            played_album: 0,
            bar: Default::default(),
            elapsed: 74.0,
            paused: true,
            covers: HashMap::new(),
        }
    }
}

impl State {
    /// The texture of an album's fake cover.
    fn cover(&mut self, ctx: &egui::Context, album: usize) -> TextureHandle {
        fake::cover(ctx, &mut self.covers, self.albums[album].seed)
    }

    /// A letter of the grid's sort list.
    fn sort_grid(&mut self, letter: char) {
        match letter {
            INVERT => self.grid_reverse = !self.grid_reverse,
            'a' | 't' | 'y' => (self.grid_sort, self.grid_reverse) = ("aty".find(letter).unwrap_or(0), false),
            _ => return,
        }
        self.grid.done_sorting();
    }

    /// A letter of the queue's sort list: number, random, invert.
    fn sort_queue(&mut self, letter: char) {
        match letter {
            'n' => {
                self.songs.sort_by(|a, b| a.secs.total_cmp(&b.secs));
                (self.queue_random, self.queue_inverted) = (false, false);
            }
            'r' => {
                self.songs.sort_by_key(|s| fake_hash(&s.title));
                (self.queue_random, self.queue_inverted) = (true, false);
            }
            INVERT => {
                self.songs.reverse();
                self.queue_inverted = !self.queue_inverted;
            }
            _ => return,
        }
        self.queue.done_sorting();
    }

    /// A letter of the hub's sort list.
    fn sort_apps(&mut self, letter: char) {
        match letter {
            INVERT => self.apps_reverse = !self.apps_reverse,
            'n' => self.apps_reverse = false,
            _ => return,
        }
        self.apps.done_sorting();
    }

    /// The albums in the grid's order, as indices.
    fn grid_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.albums.len()).collect();
        let key = |i: &usize| {
            let a = &self.albums[*i];
            match self.grid_sort {
                0 => (a.artist.clone(), a.name.clone()),
                1 => (a.name.clone(), a.artist.clone()),
                _ => (a.year.clone(), a.name.clone()),
            }
        };
        order.sort_by_key(key);
        if self.grid_reverse {
            order.reverse();
        }
        order
    }
}

/// A stable shuffle key.
fn fake_hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}

/// Every specimen, in the sidebar's order.
pub const ALL: &[Specimen] = &[
    Specimen { name: "item grid", show: album_grid, keys: Some(GRID) },
    Specimen { name: "cover page", show: now_playing, keys: Some(QUEUE) },
    Specimen { name: "split layout", show: split_layout, keys: Some(GRID) },
    Specimen { name: "detail pane", show: options_pane, keys: None },
    Specimen { name: "item list", show: queue_only, keys: Some(QUEUE) },
    Specimen { name: "playbar", show: playbar_bar, keys: None },
    Specimen { name: "key guide", show: key_guide, keys: None },
    Specimen { name: "pair list", show: pair_list, keys: None },
    Specimen { name: "search field", show: search, keys: None },
    Specimen { name: "clock", show: clock, keys: None },
    Specimen { name: "system stats", show: system_stats, keys: None },
    Specimen { name: "hub", show: hub_page, keys: Some(APPS_KEYS) },
    Specimen { name: "grant prompt", show: grant_prompt, keys: None },
    Specimen { name: "capture overlay", show: capture_overlay, keys: None },
    Specimen { name: "capture start", show: capture_start, keys: None },
];

/// The grid's keys.
const GRID: Keys = Keys { prompt: |s| &mut s.grid, sort: State::sort_grid };
/// The hub's keys.
const APPS_KEYS: Keys = Keys { prompt: |s| &mut s.apps, sort: State::sort_apps };
/// The queue's keys.
const QUEUE: Keys = Keys { prompt: |s| &mut s.queue, sort: State::sort_queue };

/// Looks a specimen up by name (case-insensitive, `-` or `_` for a space).
pub fn find(name: &str) -> Option<&'static Specimen> {
    let norm = |s: &str| s.to_lowercase().replace(['-', '_'], " ");
    ALL.iter().find(|s| norm(s.name) == norm(name))
}

/// The body text size of the current style.
fn body(ui: &Ui) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size
}

/// The item grid: search and sort above, tiles that fill the width, the highlight and Enter (here albums with covers; an
/// app launcher's icons would be the same).
fn album_grid(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let sorts = ["artist", "title", "year"];
    let mut entries: Vec<Entry> = sorts.iter().enumerate().map(|(i, n)| entry(&n[..1], n, i == st.grid_sort)).collect();
    entries.push(entry("i", "invert", st.grid_reverse));
    if let Some(letter) = st.grid.controls(ui, "grid", &entries, cx.focused) {
        st.sort_grid(letter);
    }
    let order: Vec<usize> = match st.grid.matches(st.albums.iter().map(Album::search)) {
        Some(found) => found,
        None => st.grid_order(),
    };
    let opts = grid::Opts::default();
    let picked = items::grid(ui, &mut st.grid, cx.focused, cx.pointed, order.len(), &opts, |ui, i, fit, lit| {
        let album = order[i];
        let a = &st.albums[album];
        let texture = fake::cover(ui.ctx(), &mut st.covers, a.seed);
        grid::cell(ui, fit, lit, (&texture).into(), &a.name, &a.sub())
    });
    if let Some(&album) = picked.and_then(|i| order.get(i)) {
        st.played_album = album;
        st.grid.close_after_play();
    }
}

/// The queue under the cover: the heading, search and sort when open, the songs with the playing one marked.
fn queue_rows(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let size = page::text_size(ui, 1.0);
    let album = st.played_album;
    page::heading(ui, 1.0, &st.albums[album].name, &st.albums[album].artist);
    ui.add_space(size * 1.15);
    let entries = [
        entry("n", "number", !st.queue_random && !st.queue_inverted),
        entry("r", "random", st.queue_random),
        entry("i", "invert", st.queue_inverted),
    ];
    if let Some(letter) = st.queue.controls(ui, "queue", &entries, cx.focused) {
        st.sort_queue(letter);
    }
    let visible = st
        .queue
        .matches(st.songs.iter().map(|s| s.title.as_str()))
        .unwrap_or_else(|| (0..st.songs.len()).collect::<Vec<_>>());
    let picked = items::list(ui, &mut st.queue, cx.focused, cx.pointed, visible.len(), size, |ui, i, lit| {
        let song = visible[i];
        let s = &st.songs[song];
        numbered_row(ui, size, song + 1, &s.title, &fmt_time(s.secs), st.playing == song, lit)
    });
    if let Some(&song) = picked.and_then(|i| visible.get(i)) {
        st.playing = song;
        st.queue.close_after_play();
    }
}

/// A cover page: the picture and a list with a heading, side by side in a wide pane, stacked in a tall one.
fn now_playing(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let texture = st.cover(ui.ctx(), st.played_album);
    let image = |ui: &mut Ui, side| {
        page::cover(ui, Some(&texture), side, Sense::hover());
    };
    page::cover_page(ui, image, |ui| queue_rows(ui, st, cx));
}

/// The split view: Now playing in the side panel, the grid in the rest, as the player lays them out.
fn split_layout(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (panel, frame) = layout::side_panel(ui.style(), ui.available_size(), layout::Sides::default(), false);
    panel.frame(frame).show(ui, |ui| now_playing(ui, st, &Ctx { focused: false, ..*cx }));
    egui::CentralPanel::default().frame(layout::grid(ui.style(), false)).show(ui, |ui| album_grid(ui, st, cx));
}

/// A detail pane: the picture, the heading, the options as a key guide and the details as a list.
fn options_pane(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let texture = st.cover(ui.ctx(), st.played_album);
    let a = &st.albums[st.played_album];
    let (title, sub) = (a.name.clone(), a.artist.clone());
    let pairs = pairs(&[
        ("Artist", &sub),
        ("Year", &a.year),
        ("Length", "47:12"),
        ("Added", "2024-03-18"),
        ("Path", "Massive Attack/Mezzanine (1998) [FLAC 24-96 remaster, deluxe edition]"),
    ]);
    let image = |ui: &mut Ui, side| {
        page::cover(ui, Some(&texture), side, Sense::hover());
    };
    page::cover_page(ui, image, |ui| {
        let size = page::text_size(ui, 1.0);
        page::heading(ui, 1.0, &title, &sub);
        ui.add_space(size * 0.3);
        guide(ui, &[entry("a", "add to", false), entry("q", "queue", false), entry("n", "new", false)], false);
        ui.add_space(size * 0.3);
        list(ui, &pairs, size, false);
    });
}

/// The playbar with a fake player behind it: play/pause, the seek line and the name all work.
fn playbar_bar(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let song = st.songs[st.playing].clone();
    let name = format!("{} — Massive Attack", song.title);
    let data = Data { playing: !st.paused, elapsed: st.elapsed, total: song.secs as f32, name: &name };
    ui.add_space(8.0);
    let out = playbar::show(ui, &mut st.bar, &data);
    if out.toggle {
        st.paused = !st.paused;
    }
    if let Some(secs) = out.seek {
        st.elapsed = secs;
    }
    if out.next {
        st.playing = (st.playing + 1) % st.songs.len();
    }
    if out.prev {
        st.playing = (st.playing + st.songs.len() - 1) % st.songs.len();
    }
}

/// The item list alone, in the body size.
fn queue_only(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let size = body(ui);
    let entries = [entry("n", "number", true), entry("r", "random", false), entry("i", "invert", false)];
    if let Some(letter) = st.queue.controls(ui, "queue", &entries, cx.focused) {
        st.sort_queue(letter);
    }
    let picked = items::list(ui, &mut st.queue, cx.focused, cx.pointed, st.songs.len(), size, |ui, i, lit| {
        let s = &st.songs[i];
        numbered_row(ui, size, i + 1, &s.title, &fmt_time(s.secs), st.playing == i, lit)
    });
    if let Some(i) = picked {
        st.playing = i;
    }
}

/// The key guide in its three states: a choice (the current entry underlined, the rest dimmed), actions with a playlist
/// picked by digit, and enough entries to wrap onto several lines.
fn key_guide(ui: &mut Ui, st: &mut State, _: &Ctx) {
    ui.weak("a choice");
    let names = ["artist", "title", "year", "new", "random", "invert"];
    let entries: Vec<Entry> = names.iter().enumerate().map(|(i, n)| entry(&n[..1], n, i == st.sort)).collect();
    if let Some(i) = guide(ui, &entries, true) {
        st.sort = i;
    }
    ui.add_space(12.0);
    ui.weak("actions");
    let mut entries =
        vec![entry("a", "add to playlist", false), entry("q", "queue", false), entry("n", "new playlist", false)];
    entries.extend(
        ["Night drives", "Jazz", "Concentration"]
            .iter()
            .enumerate()
            .map(|(i, p)| ((i + 1).to_string(), p.to_string(), false)),
    );
    guide(ui, &entries, false);
    ui.add_space(12.0);
    ui.weak("many entries wrap");
    let names =
        ["artist", "title", "year", "new", "random", "invert", "length", "played", "added", "genre", "composer"];
    let entries: Vec<Entry> = names.iter().map(|n| entry(&n[..1], n, false)).collect();
    guide(ui, &entries, true);
}

/// The pair list: details (a name and its value, one very long, one empty) and keybinds (an action and its key at the
/// right).
fn pair_list(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let size = body(ui);
    ui.weak("details");
    let details = pairs(&[
        ("title", "Teardrop"),
        ("artist", "Massive Attack"),
        ("year", "1998"),
        ("path", "Massive Attack/Mezzanine (1998) [FLAC 24-96 remaster, deluxe edition]/01 - Angel.flac"),
        ("comment", ""),
    ]);
    list(ui, &details, size, false);
    ui.add_space(12.0);
    ui.weak("keys");
    let keys =
        pairs(&[("Search", "f"), ("Sort", "s"), ("Options", ";"), ("Switch the view", "v"), ("Zoom in", "Ctrl +")]);
    list(ui, &keys, size, true);
}

/// The boxless search field.
fn search(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let first = !std::mem::replace(&mut st.focus, true);
    let mut focus = first;
    field(ui, Input::search(&mut st.query).clear_on_escape(false), egui::Id::unique("gallery-search"), &mut focus);
}

/// Owned pairs from literals.
fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Apps for the hub specimen: name and description, one too long for its tile, one without.
const APPS: &[(&str, &str)] = &[
    ("Calculator", "Do the sums"),
    ("Files", "Browse the file system"),
    ("Firefox", "Web browser"),
    ("GNU Image Manipulation Program", "Create images and edit photographs"),
    ("mpdgrid", "Music player for mpd"),
    ("Settings", "Sound, network, display"),
    ("Telegram", "Messaging"),
    ("Terminal", "rio, a GPU terminal emulator"),
    ("Zed", ""),
];

/// The clock and date.
fn clock(ui: &mut Ui, _: &mut State, _: &Ctx) {
    ui.add_space(90.0);
    hub::clock(ui, "14:07", "Saturday, 12 December", 160.0);
}

fn grant_prompt(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let row = |label: &str, value: &str| (label.to_string(), value.to_string());
    let content = grant::Content {
        rows: vec![
            row("Asked by", "/usr/bin/cctl (process 4121)"),
            row("Says it runs", "/usr/bin/claude"),
            row("Access", "see the windows, take screenshots, press keys, manage windows, start programs"),
            row("Lasts", "until it exits or is revoked, and covers everything it starts"),
        ],
        typed: 6,
        layout: "English (US)".into(),
        ..Default::default()
    };
    grant::draw(ui.painter(), ui.max_rect(), &content, &deskkit::theme::Palette::desk());
}

const FAKE_BATTERY: Battery = Battery { percent: 82, plugged: false };

fn fake_stats() -> [Stat<'static>; 2] {
    [Stat { label: "CPU", value: "12%", fraction: 0.12 }, Stat { label: "RAM", value: "5.1 GB", fraction: 0.32 }]
}

/// CPU, RAM and battery, quietly.
fn system_stats(ui: &mut Ui, _: &mut State, _: &Ctx) {
    ui.add_space(12.0);
    hub::stats(ui, &fake_stats(), Some(FAKE_BATTERY));
}

/// The whole hub: the clock, the search or the sort list, the apps as tiles and the stats. The apps repeat, to fill a
/// large screen and to scroll in a small one.
fn hub_page(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let slots = hub::slots(ui.available_rect_before_wrap());
    hub::place(ui, slots.clock, |ui| hub::clock(ui, "14:07", "Saturday, 12 December", slots.time_size));
    hub::place(ui, slots.stats, |ui| hub::stats(ui, &fake_stats(), Some(FAKE_BATTERY)));
    let entries = [entry("n", "name", true), entry("i", "invert", st.apps_reverse)];
    if let Some(letter) = hub::place(ui, slots.prompt, |ui| st.apps.controls(ui, "apps", &entries, cx.focused)) {
        st.sort_apps(letter);
    }
    let apps: Vec<_> = APPS.iter().cycle().take(APPS.len() * 5).collect();
    let order = st.apps.matches(apps.iter().map(|(name, _)| name)).unwrap_or_else(|| {
        let mut order: Vec<usize> = (0..apps.len()).collect();
        if st.apps_reverse {
            order.reverse();
        }
        order
    });
    let picked = hub::place(ui, slots.grid, |ui| {
        items::grid(ui, &mut st.apps, cx.focused, cx.pointed, order.len(), &hub::TILES, |ui, i, fit, lit| {
            let (name, description) = apps[order[i]];
            // The last app has no icon; the seeds are kept apart from the covers'.
            let index = order[i] % APPS.len();
            let icon = (index + 1 < APPS.len()).then(|| fake::icon(ui.ctx(), &mut st.covers, u64::MAX - index as u64));
            hub::app_tile(ui, fit, lit, name, description, icon.as_ref())
        })
    });
    if picked.is_some() {
        st.apps.close_after_play();
    }
}

/// The screenshot overlay choosing a region, over a stand-in for the frozen picture: two windows.
fn capture_overlay(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    let at = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(area.min + egui::vec2(x, y), egui::vec2(w, h)).intersect(area)
    };
    let painter = ui.painter().clone();
    painter.rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    painter.rect_filled(at(20.0, 20.0, 420.0, 340.0), 0.0, egui::Color32::from_rgb(0xc9, 0xa0, 0x9a));
    painter.rect_filled(at(460.0, 20.0, 380.0, 340.0), 0.0, egui::Color32::from_rgb(0x98, 0xc4, 0x9c));
    let lit = at(200.0, 90.0, 440.0, 200.0);
    capture::shade(&painter, area, Some(lit), &palette);
    let around = capture::Around { windows: true, monitors: false, stepped: true };
    let entries = capture::entries(&Default::default(), &Default::default(), capture::Target::Region, around);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(lit), &entries, &palette, capture::Bar { avoid: true, shimmer: None });
}

/// The overlay as it opens: the whole screen lit, the light half way through the guide's text.
fn capture_start(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    let around = capture::Around { windows: true, monitors: false, stepped: false };
    let entries = capture::entries(&Default::default(), &Default::default(), capture::Target::Screen, around);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(area), &entries, &palette, capture::Bar { avoid: false, shimmer: Some(0.5) });
}
