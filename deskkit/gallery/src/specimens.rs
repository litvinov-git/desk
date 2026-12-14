//! The components of the player on fake data, each in the states that tend to break a layout: short, long, empty. Add a
//! specimen here and it shows up in the window (`gallery`) and in the screenshots (`gallery --shot NAME`). The ones with
//! a list or a grid have a prompt, so the window's keys (search, sort, move, Enter) work on them as they do in the player.

use crate::fake::{self, Album, Song};
use deskkit::text::fmt_time;
use deskkit::{
    actions::Menu,
    bluetooth::{self, Adapter, Asked, Devices, Question},
    capture,
    clips::{Clip, Clips, Event as ClipEvent},
    grant, grid, hub,
    image::{self, Picture},
    items, layout, lock, mini, monitor,
    networks::{
        Connectivity, Device as NetDevice, Event as NetworkEvent, Field, Ip, IpField, Item as NetworkItem,
        Kind as NetKind, Network, Networks, Overview, Profile, Saved, Verb,
    },
    outputs::{Event as OutputEvent, Output, Outputs},
    page, password,
    pictures::{self, Event as PictureEvent, Item, Pictures},
    playbar::{self, Data},
    prompt::{INVERT, Mode, Prompt},
    system::{
        Battery, Bluetooth, Device, DeviceKind, Disk, History, Library, Process, ProcessOrder, Reading, Split, Status,
        Volume, Wifi,
    },
    tasks::Tasks,
    widgets::{Entry, entry, error, field, guide, list, note, numbered_row},
    windows::{Event as WindowEvent, Window, Windows},
};
use egui::{Sense, TextureHandle, Ui};
use fastframe_ui::Input;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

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
    /// The hub's processes: the one with the keys in the whole hub and on its own, then one for each state.
    tasks: [Tasks; 7],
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
    /// The stand-in for a wallpaper.
    pub wallpaper: Option<egui::TextureHandle>,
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
            tasks: fake_tasks(),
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
            wallpaper: None,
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
            'a' | 'n' | 'r' => self.apps_reverse = false,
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
    Specimen { name: "detail empty", show: options_empty, keys: None },
    Specimen { name: "detail name", show: options_name, keys: None },
    Specimen { name: "item list", show: queue_only, keys: Some(QUEUE) },
    Specimen { name: "playbar", show: playbar_bar, keys: None },
    Specimen { name: "key guide", show: key_guide, keys: None },
    Specimen { name: "pair list", show: pair_list, keys: None },
    Specimen { name: "search field", show: search, keys: None },
    Specimen { name: "password field", show: password_fields, keys: None },
    Specimen { name: "pictures", show: pictures, keys: None },
    Specimen { name: "notes", show: notes, keys: None },
    Specimen { name: "system stats", show: system_stats, keys: None },
    Specimen { name: "system stats bare", show: system_stats_bare, keys: None },
    Specimen { name: "system stats idle", show: system_stats_idle, keys: None },
    Specimen { name: "hub", show: hub_page, keys: Some(APPS_KEYS) },
    Specimen { name: "hub command", show: hub_command, keys: None },
    Specimen { name: "hub processes", show: hub_with_processes, keys: None },
    Specimen { name: "hub actions", show: hub_actions, keys: None },
    Specimen { name: "hub actions nothing", show: hub_actions_nothing, keys: None },
    Specimen { name: "hub networks", show: hub_networks, keys: None },
    Specimen { name: "hub networks listing", show: hub_networks_listing, keys: None },
    Specimen { name: "hub networks password", show: hub_networks_password, keys: None },
    Specimen { name: "hub networks rejected", show: hub_networks_rejected, keys: None },
    Specimen { name: "hub networks actions", show: hub_networks_actions, keys: None },
    Specimen { name: "hub networks busy", show: hub_networks_busy, keys: None },
    Specimen { name: "hub networks failed", show: hub_networks_failed, keys: None },
    Specimen { name: "hub networks empty", show: hub_networks_empty, keys: None },
    Specimen { name: "hub networks off", show: hub_networks_off, keys: None },
    Specimen { name: "hub networks refused", show: hub_networks_refused, keys: None },
    Specimen { name: "hub networks connecting", show: hub_networks_connecting, keys: None },
    Specimen { name: "hub networks saved", show: hub_networks_saved, keys: None },
    Specimen { name: "hub networks links", show: hub_networks_links, keys: None },
    Specimen { name: "hub networks mini", show: hub_networks_mini, keys: None },
    Specimen { name: "hub connection", show: hub_connection, keys: None },
    Specimen { name: "hub connection changed", show: hub_connection_changed, keys: None },
    Specimen { name: "hub connection typing", show: hub_connection_typing, keys: None },
    Specimen { name: "hub connection invalid", show: hub_connection_invalid, keys: None },
    Specimen { name: "hub connection new", show: hub_connection_new, keys: None },
    Specimen { name: "hub connection wireguard", show: hub_connection_wireguard, keys: None },
    Specimen { name: "hub connection vpn", show: hub_connection_vpn, keys: None },
    Specimen { name: "hub connection mini", show: hub_connection_mini, keys: None },
    Specimen { name: "hub outputs", show: hub_outputs, keys: None },
    Specimen { name: "hub outputs failed", show: hub_outputs_failed, keys: None },
    Specimen { name: "hub outputs empty", show: hub_outputs_empty, keys: None },
    Specimen { name: "hub inputs", show: hub_inputs, keys: None },
    Specimen { name: "mini cores", show: mini_cores, keys: None },
    Specimen { name: "mini cores many", show: mini_cores_many, keys: None },
    Specimen { name: "mini sound", show: mini_sound, keys: None },
    Specimen { name: "mini sound none", show: mini_sound_none, keys: None },
    Specimen { name: "hub windows", show: hub_windows, keys: None },
    Specimen { name: "hub windows listing", show: hub_windows_listing, keys: None },
    Specimen { name: "hub windows empty", show: hub_windows_empty, keys: None },
    Specimen { name: "hub windows failed", show: hub_windows_failed, keys: None },
    Specimen { name: "hub windows small", show: hub_windows_small, keys: None },
    Specimen { name: "hub pictures", show: hub_pictures, keys: None },
    Specimen { name: "hub pictures listing", show: hub_pictures_listing, keys: None },
    Specimen { name: "hub pictures empty", show: hub_pictures_empty, keys: None },
    Specimen { name: "hub pictures busy", show: hub_pictures_busy, keys: None },
    Specimen { name: "hub pictures failed", show: hub_pictures_failed, keys: None },
    Specimen { name: "hub pictures folder", show: hub_pictures_folder, keys: None },
    Specimen { name: "hub pictures small", show: hub_pictures_small, keys: None },
    Specimen { name: "hub bluetooth", show: hub_bluetooth, keys: None },
    Specimen { name: "hub bluetooth listing", show: hub_bluetooth_listing, keys: None },
    Specimen { name: "hub bluetooth scanning", show: hub_bluetooth_scanning, keys: None },
    Specimen { name: "hub bluetooth empty", show: hub_bluetooth_empty, keys: None },
    Specimen { name: "hub bluetooth off", show: hub_bluetooth_off, keys: None },
    Specimen { name: "hub bluetooth blocked", show: hub_bluetooth_blocked, keys: None },
    Specimen { name: "hub bluetooth hard blocked", show: hub_bluetooth_hard_blocked, keys: None },
    Specimen { name: "hub bluetooth no adapter", show: hub_bluetooth_no_adapter, keys: None },
    Specimen { name: "hub bluetooth no service", show: hub_bluetooth_no_service, keys: None },
    Specimen { name: "hub bluetooth actions", show: hub_bluetooth_actions, keys: None },
    Specimen { name: "hub bluetooth new actions", show: hub_bluetooth_new_actions, keys: None },
    Specimen { name: "hub bluetooth forget", show: hub_bluetooth_forget, keys: None },
    Specimen { name: "hub bluetooth connecting", show: hub_bluetooth_connecting, keys: None },
    Specimen { name: "hub bluetooth pairing", show: hub_bluetooth_pairing, keys: None },
    Specimen { name: "hub bluetooth failed", show: hub_bluetooth_failed, keys: None },
    Specimen { name: "hub bluetooth pin", show: hub_bluetooth_pin, keys: None },
    Specimen { name: "hub bluetooth passkey", show: hub_bluetooth_passkey, keys: None },
    Specimen { name: "hub bluetooth confirm", show: hub_bluetooth_confirm, keys: None },
    Specimen { name: "hub bluetooth show code", show: hub_bluetooth_show_code, keys: None },
    Specimen { name: "hub bluetooth allow", show: hub_bluetooth_allow, keys: None },
    Specimen { name: "hub bluetooth small", show: hub_bluetooth_small, keys: None },
    Specimen { name: "hub bluetooth small confirm", show: hub_bluetooth_small_confirm, keys: None },
    Specimen { name: "hub clips", show: hub_clips, keys: None },
    Specimen { name: "hub clips picture", show: hub_clips_picture, keys: None },
    Specimen { name: "hub clips search", show: hub_clips_search, keys: None },
    Specimen { name: "hub clips nothing found", show: hub_clips_nothing, keys: None },
    Specimen { name: "hub clips clear", show: hub_clips_clear, keys: None },
    Specimen { name: "hub clips listing", show: hub_clips_listing, keys: None },
    Specimen { name: "hub clips empty", show: hub_clips_empty, keys: None },
    Specimen { name: "hub clips off", show: hub_clips_off, keys: None },
    Specimen { name: "hub mini clips", show: hub_mini_clips, keys: None },
    Specimen { name: "hub wallpaper", show: hub_wallpaper, keys: None },
    Specimen { name: "hub keys", show: hub_keys, keys: None },
    Specimen { name: "hub mini", show: hub_mini, keys: Some(APPS_KEYS) },
    Specimen { name: "hub mini bare", show: hub_mini_bare, keys: None },
    Specimen { name: "hub mini info", show: hub_mini_info, keys: None },
    Specimen { name: "hub mini info long", show: hub_mini_info_long, keys: None },
    Specimen { name: "hub mini keys", show: hub_mini_keys, keys: None },
    Specimen { name: "hub tasks", show: hub_tasks, keys: None },
    Specimen { name: "hub tasks search", show: hub_tasks_search, keys: None },
    Specimen { name: "hub tasks sort", show: hub_tasks_sort, keys: None },
    Specimen { name: "hub tasks actions", show: hub_tasks_actions, keys: None },
    Specimen { name: "hub tasks failed", show: hub_tasks_failed, keys: None },
    Specimen { name: "hub tasks libraries", show: hub_tasks_libraries, keys: None },
    Specimen { name: "hub tasks libraries reading", show: hub_tasks_libraries_reading, keys: None },
    Specimen { name: "grant prompt", show: grant_prompt, keys: None },
    Specimen { name: "grant failed", show: grant_failed, keys: None },
    Specimen { name: "lock screen", show: lock_screen, keys: None },
    Specimen { name: "lock typing", show: lock_typing, keys: None },
    Specimen { name: "lock checking", show: lock_checking, keys: None },
    Specimen { name: "lock failed", show: lock_failed, keys: None },
    Specimen { name: "lock wallpaper", show: lock_wallpaper, keys: None },
    Specimen { name: "capture overlay", show: capture_overlay, keys: None },
    Specimen { name: "capture start", show: capture_start, keys: None },
    Specimen { name: "capture window", show: capture_window, keys: None },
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
    page::list_heading(ui, 1.0, &st.albums[album].name, &st.albums[album].artist);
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
    let side = panel.frame(frame).show(ui, |ui| now_playing(ui, st, &Ctx { focused: false, ..*cx }));
    let frame = layout::grid(ui.style(), false);
    let rest = egui::CentralPanel::default().frame(frame).show(ui, |ui| album_grid(ui, st, cx));
    layout::separator(ui, side.response.rect, rest.response.rect, layout::Sides::default());
}

/// A detail pane: the picture, then `page::details` with `actions` between the heading and the list.
fn pane(ui: &mut Ui, st: &mut State, actions: impl FnOnce(&mut Ui)) {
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
    page::cover_page(ui, image, |ui| page::details(ui, 1.0, &title, &sub, actions, &pairs));
}

/// The options of an item as a key guide.
fn options_pane(ui: &mut Ui, st: &mut State, _: &Ctx) {
    pane(ui, st, |ui| {
        guide(ui, &[entry("a", "add", false), entry("q", "queue", false), entry("n", "new", false)], false);
    });
}

/// Adding to a playlist when there is none.
fn options_empty(ui: &mut Ui, st: &mut State, _: &Ctx) {
    pane(ui, st, |ui| note(ui, "No playlists yet"));
}

/// Naming a new playlist.
fn options_name(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let mut focus = !std::mem::replace(&mut st.focus, true);
    let mut query = std::mem::take(&mut st.query);
    pane(ui, st, |ui| {
        let name = Input::new(&mut query).placeholder("New playlist name").align(egui::Align::Center);
        field(ui, name, egui::Id::unique("gallery-playlist"), &mut focus);
    });
    st.query = query;
}

/// The playbar with a fake player behind it: play/pause, the seek line and the name all work.
fn playbar_bar(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let song = st.songs[st.playing].clone();
    let name = format!("{} — Massive Attack", song.title);
    let data = Data { playing: !st.paused, elapsed: st.elapsed, total: song.secs as f32, name: &name };
    let out = playbar::panel(ui, &mut st.bar, &data);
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
    let mut entries = vec![entry("a", "add", false), entry("q", "queue", false), entry("n", "new", false)];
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

/// The grant prompt after a wrong password, with Caps Lock on and a command too long for a line.
fn grant_failed(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let row = |label: &str, value: &str| (label.to_string(), value.to_string());
    let content = grant::Content {
        rows: vec![
            row("Asked by", "/home/someone/.local/share/a/very/long/path/to/a/build/of/cctl (process 4121)"),
            row(
                "Says it runs",
                "/usr/bin/sh -c 'while true; do cctl screenshot; sleep 60; done' (120 more characters)",
            ),
            row("Access", "see the windows"),
            row("Lasts", "30 minutes"),
        ],
        layout: "Russian".into(),
        caps_lock: true,
        message: Some("Wrong password".into()),
        ..Default::default()
    };
    grant::draw(ui.painter(), ui.max_rect(), &content, &deskkit::theme::Palette::desk());
}

fn lock_content() -> lock::Content {
    lock::Content {
        time: "14:07".into(),
        date: "Saturday, 12 December".into(),
        battery: Some(Battery { percent: 82, plugged: false }),
        layout: "English (US)".into(),
        ..Default::default()
    }
}

/// The lock screen as it comes up.
fn lock_screen(ui: &mut Ui, _: &mut State, _: &Ctx) {
    lock::draw(ui.painter(), ui.max_rect(), &lock_content());
}

/// The lock screen over a wallpaper: stand-in shapes, dimmed as the lock's command dims a picture by default.
fn lock_wallpaper(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let area = ui.max_rect();
    let painter = &ui.painter_at(area);
    painter.rect_filled(area, 0.0, egui::Color32::from_rgb(0x50, 0x62, 0x78));
    let at = |x: f32, y: f32| area.min + area.size() * egui::vec2(x, y);
    painter.circle_filled(at(0.3, 0.35), area.height() * 0.4, egui::Color32::from_rgb(0x70, 0x60, 0x4c));
    painter.circle_filled(at(0.75, 0.8), area.height() * 0.45, egui::Color32::from_rgb(0x3c, 0x54, 0x40));
    lock::draw(painter, area, &lock::Content { wallpaper: true, ..lock_content() });
}

/// The lock screen with a password being typed, on a charger.
fn lock_typing(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content { typed: 9, battery: Some(Battery { percent: 100, plugged: true }), ..lock_content() };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The lock screen while the password is checked.
fn lock_checking(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content { typed: 9, checking: true, ..lock_content() };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The lock screen after a failure: a long message and more typed than there are dots, Caps Lock on, a low battery and
/// a long layout name.
fn lock_failed(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content {
        typed: 40,
        battery: Some(Battery { percent: 8, plugged: false }),
        layout: "English (US, intl., with dead keys and a name that goes on past its room)".into(),
        caps_lock: true,
        message: Some("The account is locked due to 3 failed logins.\n(10 minutes left to unlock)".into()),
        ..lock_content()
    };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The password field in each of its states.
fn password_fields(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let field = |typed, checking, failed| password::Field { typed, checking, failed };
    for (name, state) in [
        ("empty", field(0, false, false)),
        ("typing", field(6, false, false)),
        ("more than fit", field(40, false, false)),
        ("checking", field(6, true, false)),
        ("wrong", field(0, false, true)),
    ] {
        ui.weak(name);
        let (rect, _) = ui.allocate_exact_size(password::SIZE, Sense::hover());
        password::draw(ui.painter(), rect, state, &palette);
    }
}

/// A picture in a box: a cover, one that has not loaded, an icon, a missing icon.
fn pictures(ui: &mut Ui, st: &mut State, _: &Ctx) {
    let cover = st.cover(ui.ctx(), 0);
    let icon = fake::icon(ui.ctx(), &mut st.covers, u64::MAX);
    let size = egui::Vec2::splat(160.0);
    ui.horizontal_wrapped(|ui| {
        for picture in [
            Picture::Texture(&cover),
            Picture::Blank,
            Picture::Icon(Some(&icon), hub::ICON),
            Picture::Icon(None, hub::ICON),
        ] {
            image::show(ui, picture, size, Sense::hover());
        }
    });
}

/// The lines for when there is nothing to show, or something went wrong.
fn notes(ui: &mut Ui, _: &mut State, _: &Ctx) {
    note(ui, "No playlists yet");
    ui.add_space(12.0);
    error(ui, "Could not connect to MPD at 127.0.0.1:6600: Connection refused (os error 111). Retrying every second.");
}

/// The hub with `?`: the keybinds in the machine's place.
fn hub_keys(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub_of(ui, st, cx, |ui, rect, scale| {
        let sorts = [('a', "name"), ('n', "new"), ('o', "often")];
        hub::keys(ui, rect, scale, &Default::default(), &sorts, true);
    });
}

/// The overlay choosing one of several windows on one of several monitors.
fn capture_window(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    let lit = egui::Rect::from_min_size(area.min + egui::vec2(20.0, 80.0), egui::vec2(420.0, 280.0)).intersect(area);
    capture::shade(ui.painter(), area, Some(lit), &palette);
    let entries = capture::entries(&Default::default(), true, capture::Target::Window);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(lit), &entries, &palette, capture::Bar { avoid: false, shimmer: None });
}

/// A machine for the hub's panel, with a long process name and a busy past.
fn fake_machine() -> (Reading, History) {
    let mut history = History::default();
    for i in 0..60 {
        let t = i as f32;
        let spike = if (39..46).contains(&i) { 0.45 } else { 0.0 };
        let cpu = 0.14 + 0.1 * (t / 3.0).sin() + 0.08 * (t / 1.3).sin() + spike;
        let down = if (21..34).contains(&i) { 0.8 } else { 0.06 } + 0.1 * t.sin().abs();
        let up = 0.05 + 0.3 * (t / 5.0).sin().abs();
        let bytes = |share: f32| (share * 3_000_000.0) as u64;
        history.push(&Reading {
            cpu: cpu.clamp(0.0, 1.0),
            net_down: bytes(down),
            net_up: bytes(up),
            ..Default::default()
        });
    }
    let gib = 1024 * 1024;
    let disk = |mount: &str, used, total| Disk { mount: mount.into(), used: used * gib, total: total * gib };
    let names = [
        "firefox",
        "rio",
        "compositor",
        "a-process-with-a-name-that-does-not-fit-in-a-narrow-panel",
        "mpd",
        "Telegram",
        "mpdgrid",
        "hub",
        "pipewire",
        "Xwayland",
        "iwd",
        "dbus-broker",
        "systemd",
        "wireplumber",
    ];
    let processes = names
        .iter()
        .enumerate()
        .map(|(i, name)| Process {
            pid: 1200 + 7 * i as u32,
            started: 0,
            name: (*name).into(),
            cpu: 0.08 / (i + 1) as f32,
            memory: 1_400_000 / (i as u64 * 5 % 12 + 1),
        })
        .collect();
    let reading = Reading {
        cpu: 0.12,
        cores: vec![0.34, 0.08, 0.61, 0.05, 0.12, 0.22, 0.03, 1.0],
        frequency: Some(3200),
        temperature: Some(54.0),
        load: 0.42,
        ram_used: 5 * gib,
        ram_total: 16 * gib,
        swap_used: 164 * 1024,
        swap_total: 8 * gib,
        disks: vec![disk("/", 290, 476), disk("/home", 750, 916)],
        disk_read: 1_258_000,
        disk_write: 86_000,
        net_down: 2_500_000,
        net_up: 39_000,
        battery: Some(Battery { percent: 82, plugged: false }),
        watts: Some(7.2),
        seconds_left: Some(15_000),
        processes,
        tasks: 412,
        uptime: 273_600,
    };
    (reading, history)
}

const FAKE_TIME: monitor::Time<'static> = monitor::Time { time: "14:07", date: "Sat, 12 December" };

fn device(name: &str, battery: Option<u8>, kind: DeviceKind) -> Device {
    Device { name: name.into(), battery, kind }
}

/// The links and levels of the fake machine, everything there and on.
fn fake_status() -> Status {
    Status {
        wifi: Some(Wifi { on: true, network: Some("Homelab 5G".into()), signal: Some(-52), frequency: Some(5180) }),
        bluetooth: Some(Bluetooth {
            on: true,
            devices: vec![
                device("WH-1000XM4", Some(80), DeviceKind::Headphones),
                device("MX Master 3", Some(55), DeviceKind::Mouse),
                device("K380 Keyboard", None, DeviceKind::Keyboard),
            ],
        }),
        output: Some(Volume { level: 0.74, muted: false }),
        input: Some(Volume { level: 0.4, muted: true }),
        brightness: Some(0.6),
    }
}

/// The machine's cards on the fake machine with these links.
fn fake_panel(ui: &mut Ui, reading: &Reading, history: &History, status: &Status) {
    let (rect, scale) = lone_column(ui);
    monitor::show(ui, rect, scale, FAKE_TIME, monitor::Shown { reading, history, status });
}

/// One column of the hub, alone at the left of the specimen, and the draft's unit in it.
fn lone_column(ui: &mut Ui) -> (egui::Rect, f32) {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    let scale = (room.height() / 1032.0).min((room.width() - 48.0) / 556.0);
    let size = egui::vec2(556.0, 1032.0) * scale;
    (egui::Rect::from_min_size(room.min + egui::vec2(24.0, 0.0), size), scale)
}

/// The hub's panel alone: the clock and the machine.
fn system_stats(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (reading, history) = fake_machine();
    fake_panel(ui, &reading, &history, &fake_status());
}

/// The panel where much is off or missing: radios off, sound muted, several devices with long names, no battery, swap or
/// backlight.
fn system_stats_bare(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, history) = fake_machine();
    (reading.battery, reading.watts, reading.seconds_left, reading.swap_total) = (None, None, None, 0);
    reading.disks.truncate(1);
    let headset = "A headset with a very long name of its own".to_string();
    let status = Status {
        wifi: Some(Wifi::default()),
        bluetooth: Some(Bluetooth {
            on: true,
            devices: vec![device(&headset, None, DeviceKind::Headphones), device("Mouse", Some(5), DeviceKind::Mouse)],
        }),
        output: Some(Volume { level: 0.3, muted: true }),
        input: None,
        brightness: None,
    };
    fake_panel(ui, &reading, &history, &status);
}

/// The panel with nothing connected over Bluetooth and a single disk.
fn system_stats_idle(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, history) = fake_machine();
    reading.disks.truncate(1);
    let status = Status { bluetooth: Some(Bluetooth { on: true, devices: Vec::new() }), ..fake_status() };
    fake_panel(ui, &reading, &history, &status);
}

/// The processes' column in each of its states: the one that works, a search, the sort guide, the actions of a process
/// a signal that was refused, the libraries apart and, before they are read, waiting for them.
fn fake_tasks() -> [Tasks; 7] {
    let mut all: [Tasks; 7] = Default::default();
    (all[5].split, all[6].split) = (true, true);
    let library = |name: &str, memory, users| Library { name: name.into(), memory, users };
    all[5].got(Split {
        apart: true,
        libraries: vec![
            library("libxul.so", 129_000, 13),
            library("libLLVM.so.23.1", 89_000, 8),
            library("libgallium-26.3.1-arch1.3.so", 50_000, 1),
            library("a-library-with-a-very-long-name-of-its-own.so.6.12.1", 30_000, 27),
            library("small libraries (412)", 61_000, 0),
        ],
        own: Default::default(),
    });
    all[1].prompt.open_search();
    all[1].prompt.query = "mpd".into();
    all[2].prompt.mode = Mode::Sort;
    all[2].order = ProcessOrder::Cpu;
    let (reading, _) = fake_machine();
    all[3].ask(&reading.processes[3]);
    all[4].fail("systemd: Operation not permitted (os error 1)".into());
    all
}

fn lone_tasks(ui: &mut Ui, st: &mut State, cx: &Ctx, state: usize) {
    let (reading, _) = fake_machine();
    let (rect, scale) = lone_column(ui);
    // With the keys, or its states would all show the hints of a column that is looked at from the other.
    st.tasks[state].show(ui, rect, scale, scale, &Default::default(), &reading, true, cx.pointed, false);
}

fn hub_tasks(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 0);
}

fn hub_tasks_search(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 1);
}

fn hub_tasks_sort(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 2);
}

fn hub_tasks_actions(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 3);
}

fn hub_tasks_failed(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 4);
}

fn hub_tasks_libraries(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 5);
}

fn hub_tasks_libraries_reading(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    lone_tasks(ui, st, cx, 6);
}

/// The hub's menu (Space), with `query` searched for, built anew each frame.
fn lone_actions(ui: &mut Ui, cx: &Ctx, query: &str) {
    let (rect, scale) = lone_column(ui);
    let mut menu = Menu::default();
    menu.prompt.query = query.into();
    menu.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false);
}

fn hub_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_actions(ui, cx, "");
}

fn hub_actions_nothing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_actions(ui, cx, "zzz");
}

fn fake_networks() -> Vec<Network> {
    let network =
        |ssid: &str, signal, secured, saved, active| Network { ssid: ssid.into(), signal, secured, saved, active };
    vec![
        network("Homelab 5G", 92, true, true, true),
        network("Homelab", 81, true, true, false),
        network("Cafe on the corner, with a name far too long to fit on one line of the list", 64, false, false, false),
        network("eduroam", 55, true, false, false),
        network("DIRECT-printer", 23, true, false, false),
    ]
}

/// The networks' list, brought into a state by what the machine reports and by `then`, built anew each frame.
fn lone_networks(ui: &mut Ui, cx: &Ctx, events: Vec<NetworkEvent>, then: impl FnOnce(&mut Networks)) {
    let (rect, scale) = lone_column(ui);
    let mut networks = Networks::default();
    for event in events {
        networks.got(event);
    }
    then(&mut networks);
    networks.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false);
}

fn networks_listed() -> NetworkEvent {
    NetworkEvent::Listed { networks: fake_networks(), scanning: false }
}

fn hub_networks(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // The search left, so the keys show.
    lone_networks(ui, cx, vec![networks_listed()], |n| n.prompt.leave_field());
}

fn hub_networks_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, Vec::new(), |_| {});
}

fn hub_networks_password(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let asked = NetworkEvent::Password { ssid: "eduroam".into(), rejected: false };
    lone_networks(ui, cx, vec![networks_listed(), asked], |_| {});
}

fn hub_networks_rejected(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let asked = NetworkEvent::Password { ssid: "eduroam".into(), rejected: true };
    lone_networks(ui, cx, vec![networks_listed(), asked], |_| {});
}

fn hub_networks_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // As Enter on the one in use.
    lone_networks(ui, cx, vec![networks_listed()], |n| n.ask("Homelab 5G"));
}

fn hub_networks_busy(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // Nothing is carried out: only what the list shows of it.
    lone_networks(ui, cx, vec![networks_listed()], |n| {
        let _ = n.carry(Verb::Disconnect, NetworkItem::Network("Homelab 5G".into()));
    });
}

fn hub_networks_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = NetworkEvent::Failed("NetworkManager is not running".into());
    lone_networks(ui, cx, vec![failed], |_| {});
}

fn hub_networks_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, vec![NetworkEvent::Listed { networks: Vec::new(), scanning: false }], |_| {});
}

/// A clipboard's history: a long text, lines of code, an address, a picture and short ones.
fn fake_clips() -> Vec<Clip> {
    let texts = [
        "cargo build --release --locked -p hub",
        "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n",
        "https://example.org/a/very/long/address/that/does/not/fit/on/one/row?with=parameters&and=more&of=them",
    ];
    let mut clips: Vec<Clip> = texts.iter().zip(1..).map(|(text, id)| Clip::text(id, (*text).into())).collect();
    let (width, height) = (320, 180);
    let pixels = (0..width * height)
        .map(|i| egui::Color32::from_rgb((i % width * 255 / width) as u8, (i / width * 255 / height) as u8, 0x90))
        .collect();
    let thumb = Arc::new(egui::ColorImage::new([width, height], pixels));
    clips.push(Clip::image(4, thumb, [2560, 1440], 1_830_000));
    let long = "A paragraph copied from somewhere, long enough to be wrapped over several lines in the preview. ";
    clips.push(Clip::text(5, long.repeat(40).into()));
    let short = ["litvinov", "#1d1f21", "Ünïcode — тоже текст", "42"];
    clips.extend(short.iter().zip(6..).map(|(text, id)| Clip::text(id, (*text).into())));
    clips
}

/// The history, brought into a state by `then` once: it is kept, as the textures of its pictures are.
fn show_clips<F: FnOnce(&mut Clips)>(
    ui: &mut Ui,
    cx: &Ctx,
    (rect, scale, unit): (egui::Rect, f32, f32),
    events: Vec<ClipEvent>,
    then: F,
) {
    let id = egui::Id::unique(std::any::type_name::<F>());
    let kept = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Option<Clips>>>>(id).clone());
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    let clips = kept.get_or_insert_with(|| {
        let mut clips = Clips::default();
        events.into_iter().for_each(|event| clips.got(event));
        then(&mut clips);
        clips
    });
    clips.show(ui, rect, scale, unit, &Default::default(), true, cx.pointed, false);
}

fn lone_clips(ui: &mut Ui, cx: &Ctx, events: Vec<ClipEvent>, then: impl FnOnce(&mut Clips)) {
    let (rect, scale) = lone_column(ui);
    show_clips(ui, cx, (rect, scale, scale), events, then);
}

fn hub_clips(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // The search left, so the keys show.
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.leave_field());
}

fn hub_clips_picture(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.selected = 3);
}

fn hub_clips_search(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.query = "lines".into());
}

fn hub_clips_nothing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.query = "zzz".into());
}

fn hub_clips_clear(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], Clips::ask_clear);
}

fn hub_clips_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, Vec::new(), |_| {});
}

fn hub_clips_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(Vec::new())], |_| {});
}

fn hub_clips_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let off = ClipEvent::Off("Not recording: the compositor has no data control".into());
    lone_clips(ui, cx, vec![off], |_| {});
}

/// The history in the mini hub's small card, the preview beside the list.
fn hub_mini_clips(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    mini::info(ui, &areas, FAKE_TIME.time, FAKE_TIME.date, &pairs(&[("Clips", "9")]));
    let unit = mini::list_unit(&areas, ui.ctx());
    let at = (areas.body, areas.scale, unit);
    show_clips(ui, cx, at, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.leave_field());
}

/// The lists and the switches beside the networks.
fn fake_overview() -> Overview {
    let saved = |uuid: &str, name: &str, kind, active, autoconnect| Saved {
        uuid: uuid.into(),
        name: name.into(),
        kind,
        active,
        autoconnect,
    };
    let device = |name: &str, kind, state: &str, connection: Option<&str>, address: Option<&str>| NetDevice {
        name: name.into(),
        kind,
        state: state.into(),
        connection: connection.map(|c| (c.into(), "u1".into())),
        connected: connection.is_some(),
        address: address.map(Into::into),
    };
    Overview {
        connectivity: Connectivity::Online,
        saved: vec![
            saved("u1", "Homelab 5G", NetKind::Wifi, true, true),
            saved("u2", "Work tunnel to the office in the other city, the long way round", NetKind::Vpn, false, false),
            saved("u3", "wg0", NetKind::WireGuard, false, true),
            saved("u4", "Wired connection 1", NetKind::Wired, false, true),
            saved("u5", "eduroam", NetKind::Wifi, false, false),
        ],
        devices: vec![
            device("wlan0", NetKind::Wifi, "connected", Some("Homelab 5G"), Some("192.168.100.123/24")),
            device("enp0s31f6", NetKind::Wired, "unavailable", None, None),
            device("br0", NetKind::Other, "connecting", None, None),
        ],
        ..Overview::default()
    }
}

fn overview_listed() -> Vec<NetworkEvent> {
    vec![NetworkEvent::Overview(fake_overview()), networks_listed()]
}

/// A key to the list, as the hub passes one.
fn network_key(networks: &mut Networks, key: egui::Key) {
    let modifiers = Default::default();
    let event = egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    let _ = networks.event(&event, &Default::default());
}

fn hub_networks_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let off = Overview { wifi: false, ..fake_overview() };
    let events = vec![NetworkEvent::Overview(off), NetworkEvent::Listed { networks: Vec::new(), scanning: false }];
    lone_networks(ui, cx, events, |n| n.prompt.leave_field());
}

fn hub_networks_refused(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let refused = NetworkEvent::Refused { ssid: "Homelab".into(), error: "no address was given (DHCP)".into() };
    lone_networks(ui, cx, vec![networks_listed(), refused], |_| {});
}

fn hub_networks_connecting(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, vec![networks_listed()], |n| {
        let _ = n.carry(Verb::Connect, NetworkItem::Network("Homelab".into()));
        n.prompt.leave_field();
    });
}

/// The second list, the search left.
fn to_saved(networks: &mut Networks) {
    network_key(networks, egui::Key::Escape);
    network_key(networks, egui::Key::V);
}

fn hub_networks_saved(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, overview_listed(), to_saved);
}

fn hub_networks_links(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, overview_listed(), |n| {
        to_saved(n);
        network_key(n, egui::Key::V);
    });
}

/// The networks' card in the body of the small hub.
fn small_networks(ui: &mut Ui, cx: &Ctx, events: Vec<NetworkEvent>, then: impl FnOnce(&mut Networks)) {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    let rect = egui::Rect::from_min_size(room.min, egui::vec2(760.0, 430.0).min(room.size()));
    let mut networks = Networks::default();
    for event in events {
        networks.got(event);
    }
    then(&mut networks);
    networks.show(ui, rect, 1.0, 0.9, &Default::default(), true, cx.pointed, false);
}

fn hub_networks_mini(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_networks(ui, cx, overview_listed(), |n| n.prompt.leave_field());
}

/// A saved Wi-Fi connection as its form shows it.
fn fake_profile() -> Profile {
    let mut p = Profile::new(NetKind::Wifi);
    p.uuid = Some("u1".into());
    p.load(Field::Name, "Homelab 5G");
    p.load(Field::Ssid, "Homelab 5G");
    p.load(Field::KeyMgmt, "wpa-psk");
    p.stored.insert(Field::Password);
    p.details = [("Device", "wlan0, connected"), ("Signal", "92%"), ("IPv4 address", "192.168.100.123/24")]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
    p
}

fn form(profile: Profile) -> Vec<NetworkEvent> {
    vec![NetworkEvent::Edit(Box::new(profile))]
}

fn hub_connection(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, form(fake_profile()), |_| {});
}

fn hub_connection_changed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = fake_profile();
    p.set(Field::Ip(Ip::V4, IpField::Method), "manual");
    p.set(Field::Ip(Ip::V4, IpField::Addresses), "192.168.100.5/24, 10.0.0.5/8, 172.16.254.100/16, 192.168.7.7/24");
    p.set(Field::Ip(Ip::V4, IpField::Gateway), "192.168.100.1");
    p.set_secret(Field::Password, deskkit::fields::Secret::new("twelve chars".into()));
    lone_networks(ui, cx, form(p), |n| {
        // Down to the address.
        for _ in 0..17 {
            network_key(n, egui::Key::ArrowDown);
        }
    });
}

fn hub_connection_typing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_networks(ui, cx, form(fake_profile()), |n| {
        network_key(n, egui::Key::Enter);
        let text = " in the room at the very end of the corridor, upstairs";
        let _ = n.event(&egui::Event::Text(text.into()), &Default::default());
    });
}

fn hub_connection_invalid(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = fake_profile();
    p.set(Field::Priority, "first");
    let mut events = form(p);
    events.push(NetworkEvent::Invalid { field: Field::Priority, error: "first is not a number that will do".into() });
    lone_networks(ui, cx, events, |_| {});
}

fn hub_connection_new(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::Wifi);
    p.set(Field::Ssid, "eduroam");
    p.set(Field::KeyMgmt, "wpa-eap");
    lone_networks(ui, cx, form(p), |_| {});
}

fn hub_connection_wireguard(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::WireGuard);
    p.uuid = Some("u3".into());
    p.load(Field::Name, "wg0");
    p.load(Field::Interface, "wg0");
    p.load(Field::PeerKey, "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=");
    p.load(Field::PeerEndpoint, "vpn.example.org:51820");
    p.load(Field::PeerAllowed, "0.0.0.0/0, ::/0");
    p.stored.insert(Field::WgPrivateKey);
    lone_networks(ui, cx, form(p), |_| {});
}

fn hub_connection_vpn(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let mut p = Profile::new(NetKind::Vpn);
    p.uuid = Some("u2".into());
    p.load(Field::Name, "Work tunnel to the office in the other city, the long way round");
    p.load(Field::VpnService, "org.freedesktop.NetworkManager.openvpn");
    p.load(Field::VpnData("remote".into()), "vpn.example.org");
    p.load(Field::VpnData("connection-type".into()), "password");
    p.load(Field::VpnData("username".into()), "vladimir");
    lone_networks(ui, cx, form(p), |_| {});
}

fn hub_connection_mini(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_networks(ui, cx, form(fake_profile()), |_| {});
}

fn lone_outputs(ui: &mut Ui, cx: &Ctx, event: OutputEvent) {
    let (rect, scale) = lone_column(ui);
    let mut outputs = Outputs::default();
    outputs.got(event);
    outputs.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false);
}

fn hub_outputs(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let output = |description: &str, default| Output {
        name: description.into(),
        description: description.into(),
        default,
        input: false,
        level: Some(0.6),
        muted: false,
    };
    let outputs = vec![
        output("Built-in Audio Analog Stereo", true),
        output("WH-1000XM4", false),
        output("HDMI / DisplayPort 3 of a graphics card with a very long name of its own, Digital Stereo", false),
    ];
    lone_outputs(ui, cx, OutputEvent::Listed(outputs));
}

fn hub_outputs_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_outputs(ui, cx, OutputEvent::Failed("pactl is not installed".into()));
}

fn hub_outputs_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_outputs(ui, cx, OutputEvent::Listed(Vec::new()));
}

fn hub_inputs(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let input = |description: &str, default| Output {
        name: description.into(),
        description: description.into(),
        default,
        input: true,
        level: Some(0.8),
        muted: false,
    };
    let (rect, scale) = lone_column(ui);
    let mut outputs = Outputs::default();
    let inputs = vec![input("Internal Microphone", true), input("USB Camera Analog Mono", false)];
    outputs.got(OutputEvent::Listed(inputs));
    outputs.panel(deskkit::nav::Direction::Right);
    outputs.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false);
}

/// The mini hub's card with its header drawn by `head`.
fn mini_head(ui: &mut Ui, head: impl FnOnce(&mut Ui, &deskkit::mini::Areas)) {
    let areas = deskkit::mini::areas(ui.max_rect());
    deskkit::mini::frame(ui, &areas);
    head(ui, &areas);
}

fn mini_cores(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (reading, _) = fake_machine();
    mini_head(ui, |ui, areas| deskkit::mini::cores(ui, areas, "14:32", "Mon, 14 December", &reading));
}

fn mini_cores_many(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let (mut reading, _) = fake_machine();
    reading.cores = (0..64).map(|i| (i * 37 % 101) as f32 / 100.0).collect();
    mini_head(ui, |ui, areas| deskkit::mini::cores(ui, areas, "14:32", "Mon, 14 December", &reading));
}

fn mini_sound(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let sound = |name: &str, level, muted| deskkit::mini::Sound { name: name.into(), level, muted };
    let output =
        sound("HDMI / DisplayPort 3 of a graphics card with a very long name, Digital Stereo", Some(1.3), false);
    let input = sound("Internal Microphone", Some(0.8), true);
    mini_head(ui, |ui, areas| {
        deskkit::mini::sound(ui, areas, "14:32", "Mon, 14 December", Some(&output), Some(&input));
    });
}

fn mini_sound_none(ui: &mut Ui, _: &mut State, _: &Ctx) {
    mini_head(ui, |ui, areas| deskkit::mini::sound(ui, areas, "14:32", "Mon, 14 December", None, None));
}

/// The hub as it is by default: the machine and the apps, which stay in the middle. The apps repeat, to fill a large
/// screen and to scroll in a small one.
fn hub_page(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), false);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, columns.scale, FAKE_TIME, shown);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
}

/// The hub with its config's `processes = true`: the processes beside the apps.
fn hub_with_processes(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (reading, history) = fake_machine();
    let status = fake_status();
    hub_of(ui, st, cx, |ui, rect, scale| {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, scale, FAKE_TIME, shown);
    });
}

/// The apps' column with a typed command: its row, lit, over an application found with it.
fn hub_command(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    let unit = columns.scale * ui.ctx().zoom_factor();
    let keys = Default::default();
    let chips = [('a', "A–Z", false), ('n', "New", false), ('o', "Often", true)];
    let doing = hub::Doing::of(&st.apps, true, false);
    let mut typed: Prompt = Prompt::lit();
    typed.open_search();
    typed.query = "foot -e htop".into();
    let search = |ui: &mut Ui, room, font| {
        typed.search_box(ui, "command", room, font, &hub::search_hint(42, "application", "applications"), false);
    };
    let (room, _) = hub::apps_card(ui, columns.apps, columns.scale, doing, true, &chips, &keys, search);
    let _ = cx;
    let mut list = hub::list_ui(ui, room, "apps");
    hub::command_row(&mut list, unit, true, "foot -e htop --sort-key PERCENT_MEM --tree --user someone-with-a-name");
    let (name, about) = APPS[0];
    hub::app_row(&mut list, unit, false, name, about, None);
}

/// The hub over a wallpaper: stand-in shapes, dimmed as `hub wallpaper` dims a picture by default.
fn hub_wallpaper(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let picture = st.wallpaper.get_or_insert_with(|| {
        let (w, h) = (320, 180);
        let shade = |x: i32, y: i32| {
            let inside = |cx: i32, cy: i32, r: i32| (x - cx).pow(2) + (y - cy).pow(2) < r * r;
            if inside(240, 144, 80) {
                egui::Color32::from_rgb(0x1e, 0x2a, 0x20)
            } else if inside(96, 63, 72) {
                egui::Color32::from_rgb(0x38, 0x30, 0x26)
            } else {
                egui::Color32::from_rgb(0x28, 0x31, 0x3c)
            }
        };
        let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| shade(x, y)).collect();
        let image = egui::ColorImage::new([w as usize, h as usize], pixels);
        ui.ctx().load_texture("wallpaper", image, egui::TextureOptions::LINEAR)
    });
    let picture = picture.clone();
    hub::look(ui, Some(&picture));
    let (reading, history) = fake_machine();
    let status = fake_status();
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        let shown = monitor::Shown { reading: &reading, history: &history, status: &status };
        monitor::show(ui, rect, columns.scale, FAKE_TIME, shown);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
    if let Some(rect) = columns.tasks {
        st.tasks[0].show(ui, rect, columns.scale, unit, &Default::default(), &reading, false, cx.pointed, false);
    }
}

/// The hub's columns with `machine` in the first. The window's keys go to the apps; the processes take the pointer.
fn hub_of(ui: &mut Ui, st: &mut State, cx: &Ctx, machine: impl FnOnce(&mut Ui, egui::Rect, f32)) {
    hub::look(ui, None);
    let columns = hub::columns(ui.available_rect_before_wrap(), true);
    hub::separators(ui, &columns);
    let unit = columns.scale * ui.ctx().zoom_factor();
    if let Some(rect) = columns.machine {
        machine(ui, rect, columns.scale);
    }
    hub_apps(ui, st, cx, columns.apps, columns.scale, unit);
    if let Some(rect) = columns.tasks {
        let (reading, _) = fake_machine();
        st.tasks[0].show(ui, rect, columns.scale, unit, &Default::default(), &reading, false, cx.pointed, false);
    }
}

fn hub_apps(ui: &mut Ui, st: &mut State, cx: &Ctx, rect: egui::Rect, scale: f32, unit: f32) {
    let mut chips = vec![('a', "A–Z", false), ('n', "New", false), ('o', "Often", true)];
    chips.push((INVERT, "Invert", st.apps_reverse));
    // The hub as it opens: the apps have the keys.
    let typed = st.apps.takes_text();
    let doing = hub::Doing::of(&st.apps, true, false);
    let prompt = &mut st.apps;
    let search = |ui: &mut Ui, room, font| {
        prompt.search_box(
            ui,
            "apps",
            room,
            font,
            &hub::search_hint(APPS.len() * 5, "application", "applications"),
            cx.focused,
        );
    };
    let keys = Default::default();
    let (room, picked) = hub::apps_card(ui, rect, scale, doing, typed, &chips, &keys, search);
    if let Some(letter) = picked {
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
    let size = hub::row_height(unit) / deskkit::theme::metrics(ui.ctx()).row;
    let mut list = hub::list_ui(ui, room, "apps");
    let picked = items::list(&mut list, &mut st.apps, cx.focused, cx.pointed, order.len(), size, |ui, i, lit| {
        let (name, about) = apps[order[i]];
        // The last app has no icon; the seeds are kept apart from the covers'.
        let index = order[i] % APPS.len();
        let icon = (index + 1 < APPS.len()).then(|| fake::icon(ui.ctx(), &mut st.covers, u64::MAX - index as u64));
        hub::app_row(ui, unit, lit, name, about, icon.as_ref())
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
    let entries = capture::entries(&Default::default(), true, capture::Target::Region);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(lit), &entries, &palette, capture::Bar { avoid: true, shimmer: None });
}

/// The overlay as it opens: the whole screen slightly veiled, the light half way through the guide's text.
fn capture_start(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    ui.painter().rect_filled(area, 0.0, capture::veil(&palette));
    let entries = capture::entries(&Default::default(), true, capture::Target::Screen);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(area), &entries, &palette, capture::Bar { avoid: false, shimmer: Some(0.5) });
}

/// The mini hub's card in the middle of the specimen, over a ground that stands for the windows under it.
fn mini_card(ui: &mut Ui) -> mini::Areas {
    let room = ui.available_rect_before_wrap();
    ui.painter().rect_filled(room, 0.0, egui::Color32::from_rgb(0x2a, 0x31, 0x40));
    ui.painter().rect_filled(room, 0.0, mini::DIM);
    let size = room.size().min(mini::SIZE + egui::Vec2::splat(32.0)) - egui::Vec2::splat(32.0);
    let areas = mini::areas(egui::Rect::from_center_size(room.center(), size));
    mini::frame(ui, &areas);
    areas
}

fn mini_brief(ui: &mut Ui, areas: &mini::Areas, reading: &Reading, connection: &mini::Connection) {
    let (time, date) = (FAKE_TIME.time, FAKE_TIME.date);
    mini::brief(ui, areas, mini::Brief { time, date, reading, connection });
}

/// The mini hub as it opens: the machine in brief over the applications.
fn hub_mini(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let (reading, _) = fake_machine();
    let connection = mini::Connection { name: "Homelab 5G".into(), detail: "Wi-Fi · -52 dBm".into() };
    mini_brief(ui, &areas, &reading, &connection);
    let unit = mini::list_unit(&areas, ui.ctx());
    hub_apps(ui, st, cx, areas.body, areas.scale, unit);
}

/// The mini hub on a machine without a battery and with no network, on its actions.
fn hub_mini_bare(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let (mut reading, _) = fake_machine();
    (reading.battery, reading.seconds_left, reading.temperature) = (None, None, None);
    mini_brief(ui, &areas, &reading, &Default::default());
    let unit = mini::list_unit(&areas, ui.ctx());
    Menu::default().show(ui, areas.body, areas.scale, unit, &Default::default(), true, cx.pointed, false);
}

/// The mini hub on a tool that says something about its subject.
fn hub_mini_info(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let said = pairs(&[("Network", "Homelab 5G"), ("Signal", "-52 dBm"), ("Band", "5.2 GHz")]);
    mini::info(ui, &areas, FAKE_TIME.time, FAKE_TIME.date, &said);
    let unit = mini::list_unit(&areas, ui.ctx());
    let mut networks = Networks::default();
    networks.got(networks_listed());
    networks.prompt.leave_field();
    networks.show(ui, areas.body, areas.scale, unit, &Default::default(), true, cx.pointed, false);
}

/// The same with more to say than a row holds, and longer than its room.
fn hub_mini_info_long(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let said = pairs(&[
        ("Output", "HDMI / DisplayPort 3 of a graphics card with a very long name of its own"),
        ("Volume", "74%"),
        ("Input", "Built-in Audio Analog Stereo"),
        ("Level", "Muted"),
        ("Rate", "48 kHz"),
        ("Format", "s32le"),
    ]);
    mini::info(ui, &areas, FAKE_TIME.time, FAKE_TIME.date, &said);
    let unit = mini::list_unit(&areas, ui.ctx());
    let mut outputs = Outputs::default();
    outputs.got(OutputEvent::Listed(Vec::new()));
    outputs.show(ui, areas.body, areas.scale, unit, &Default::default(), true, cx.pointed, false);
}

/// The mini hub with `?`: the keybinds over the whole card.
fn hub_mini_keys(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let areas = mini_card(ui);
    let sorts = [('a', "name"), ('n', "new"), ('o', "often")];
    mini::keys(ui, &areas, &Default::default(), &sorts, false);
}

fn fake_bluetooth() -> Vec<bluetooth::Device> {
    use bluetooth::Kind;
    let device = |name: &str, kind, paired, connected, battery, rssi| bluetooth::Device {
        id: name.into(),
        name: name.into(),
        kind,
        paired,
        trusted: paired,
        connected,
        battery,
        rssi,
    };
    let long = "Living room soundbar with a name far too long to fit on one line of the list, second floor";
    vec![
        device("WH-1000XM4", Kind::Headphones, true, true, Some(72), None),
        device("MX Master 3S", Kind::Mouse, true, true, Some(9), None),
        device("Keychron K2", Kind::Keyboard, true, false, None, None),
        device(long, Kind::Speaker, true, false, None, None),
        device("Pixel 8", Kind::Phone, false, false, None, Some(-58)),
        device("Xbox Wireless Controller", Kind::Gamepad, false, false, None, Some(-74)),
        device("ThinkPad", Kind::Computer, false, false, None, Some(-86)),
        device("Tile", Kind::Other, false, false, None, Some(-90)),
    ]
}

fn bluetooth_listed(adapter: Adapter, scanning: bool, devices: Vec<bluetooth::Device>) -> bluetooth::Event {
    bluetooth::Event::Listed { adapter, scanning, devices }
}

fn bluetooth_on() -> bluetooth::Event {
    bluetooth_listed(Adapter::On, false, fake_bluetooth())
}

/// The devices' list in `rect`, brought into a state as the networks' is; its search left, so that the keys show.
fn bluetooth_in(
    ui: &mut Ui,
    cx: &Ctx,
    (rect, scale): (egui::Rect, f32),
    events: Vec<bluetooth::Event>,
    then: impl FnOnce(&mut Devices),
) {
    let mut devices = Devices::default();
    devices.prompt.leave_field();
    for event in events {
        devices.got(event);
    }
    then(&mut devices);
    devices.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false);
}

fn lone_bluetooth(ui: &mut Ui, cx: &Ctx, events: Vec<bluetooth::Event>, then: impl FnOnce(&mut Devices)) {
    let place = lone_column(ui);
    bluetooth_in(ui, cx, place, events, then);
}

/// A card as small as a mini view's.
fn small_bluetooth(ui: &mut Ui, cx: &Ctx, events: Vec<bluetooth::Event>) {
    hub::look(ui, None);
    let min = ui.available_rect_before_wrap().min;
    let rect = egui::Rect::from_min_size(min, egui::vec2(700.0, 400.0));
    bluetooth_in(ui, cx, (rect, 1.0), events, |_| {});
}

fn bluetooth_asked(asked: Asked) -> bluetooth::Event {
    let name = "Keychron K2 Wireless Mechanical Keyboard".to_string();
    bluetooth::Event::Ask(Question { id: 1, device: name.clone(), name, asked })
}

fn hub_bluetooth(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |_| {});
}

fn hub_bluetooth_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, Vec::new(), |_| {});
}

fn hub_bluetooth_scanning(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::On, true, fake_bluetooth())], |_| {});
}

fn hub_bluetooth_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::On, false, Vec::new())], |_| {});
}

/// The saved ones are still listed.
fn bluetooth_saved() -> Vec<bluetooth::Device> {
    let mut devices = fake_bluetooth();
    devices.retain(|d| d.saved());
    for d in &mut devices {
        (d.connected, d.battery) = (false, None);
    }
    devices
}

fn hub_bluetooth_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::Off, false, bluetooth_saved())], |_| {});
}

fn hub_bluetooth_blocked(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let adapter = Adapter::Blocked { hard: false };
    lone_bluetooth(ui, cx, vec![bluetooth_listed(adapter, false, bluetooth_saved())], |_| {});
}

fn hub_bluetooth_hard_blocked(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let adapter = Adapter::Blocked { hard: true };
    lone_bluetooth(ui, cx, vec![bluetooth_listed(adapter, false, Vec::new())], |_| {});
}

fn hub_bluetooth_no_adapter(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::Missing, false, Vec::new())], |_| {});
}

fn hub_bluetooth_no_service(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_listed(Adapter::NoService, false, Vec::new())], |_| {});
}

fn hub_bluetooth_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| d.ask("WH-1000XM4"));
}

fn hub_bluetooth_new_actions(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| d.ask("Pixel 8"));
}

fn hub_bluetooth_forget(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Forget, "Keychron K2".into());
    });
}

fn hub_bluetooth_connecting(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Connect, "Keychron K2".into());
    });
}

fn hub_bluetooth_pairing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on()], |d| {
        let _ = d.carry(bluetooth::Verb::Pair, "Xbox Wireless Controller".into());
    });
}

fn hub_bluetooth_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = bluetooth::Event::Failed("The device does not answer: is it on and near?".into());
    lone_bluetooth(ui, cx, vec![bluetooth_on(), failed], |_| {});
}

fn hub_bluetooth_pin(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Pin)], |_| {});
}

fn hub_bluetooth_passkey(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Passkey)], |d| {
        let typed = egui::Event::Text("4821".into());
        let _ = d.event(&typed, &Default::default());
    });
}

fn hub_bluetooth_confirm(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Confirm(42_917))], |_| {});
}

fn hub_bluetooth_show_code(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let shown = Asked::Show { code: "730164".into(), typed: Some(3) };
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(shown)], |_| {});
}

fn hub_bluetooth_allow(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let service = Asked::Service("0000110b-0000-1000-8000-00805f9b34fb".into());
    lone_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(service)], |_| {});
}

fn hub_bluetooth_small(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_bluetooth(ui, cx, vec![bluetooth_on()]);
}

fn hub_bluetooth_small_confirm(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    small_bluetooth(ui, cx, vec![bluetooth_on(), bluetooth_asked(Asked::Confirm(123_456))]);
}

/// The windows' list in `room` (a column, or the small area the mini view has), as `event` leaves it.
fn lone_windows(ui: &mut Ui, cx: &Ctx, room: (egui::Rect, f32), event: Option<WindowEvent>, search_left: bool) {
    let (rect, scale) = room;
    let mut windows = Windows::default();
    if let Some(event) = event {
        windows.got(event);
    }
    if search_left {
        windows.prompt.leave_field();
    }
    windows.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false, |_, _| None);
}

/// The area a mini view gives a card.
fn small_card(ui: &mut Ui) -> (egui::Rect, f32) {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    (egui::Rect::from_min_size(room.min + egui::vec2(24.0, 24.0), egui::vec2(700.0, 400.0)), 1.0)
}

fn fake_windows() -> WindowEvent {
    let window = |id, app: &str, title: &str, workspace: &str, focused| Window {
        id,
        app: app.into(),
        title: title.into(),
        workspace: workspace.into(),
        focused,
    };
    WindowEvent::Listed(vec![
        window(1, "rio", "~/desk: cargo build", "A", true),
        window(
            2,
            "firefox",
            "A page with a title far too long to fit on one line of the list, Mozilla Firefox",
            "F",
            false,
        ),
        window(3, "mpdgrid", "mpdgrid", "V", false),
        window(4, "org.telegram.desktop", "Telegram", "X", false),
        window(5, "zapfast", "", "Z", false),
    ])
}

fn hub_windows(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(fake_windows()), true);
}

fn hub_windows_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, None, false);
}

fn hub_windows_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(WindowEvent::Listed(Vec::new())), false);
}

fn hub_windows_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = WindowEvent::Failed("The compositor shows windows only to the hub it starts itself".into());
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(failed), false);
}

fn hub_windows_small(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = small_card(ui);
    lone_windows(ui, cx, room, Some(fake_windows()), true);
}

fn fake_pictures() -> PictureEvent {
    let names = [
        "Dark/leaves_dark",
        "Dark/rock",
        "Light/a picture with a name far too long for its tile",
        "forest",
        "mountains",
        "sea",
        "snow",
        "stars",
        "street",
    ];
    let pictures = names.map(|name| Item { path: format!("/w/{name}.jpg").into(), name: name.into() }).to_vec();
    PictureEvent::Listed { pictures, folder: "~/Pictures/Wallpapers".into(), current: Some("/w/Dark/rock.jpg".into()) }
}

/// The pictures' grid, with stand-in small copies; the last one has none yet.
fn lone_pictures(ui: &mut Ui, st: &mut State, cx: &Ctx, room: (egui::Rect, f32), events: Vec<PictureEvent>) {
    let (rect, scale) = room;
    let mut pictures = Pictures::default();
    for event in events {
        pictures.got(event);
    }
    let ctx = ui.ctx().clone();
    let thumbnail = |path: &std::path::Path| {
        let name = path.to_string_lossy();
        (!name.ends_with("street.jpg")).then(|| landscape(&ctx, &mut st.covers, fake_hash(&name)))
    };
    pictures.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false, thumbnail);
}

fn hub_pictures(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, room, vec![fake_pictures()]);
}

fn hub_pictures_listing(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, room, Vec::new());
}

fn hub_pictures_empty(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let none = PictureEvent::Listed { pictures: Vec::new(), folder: "~/Pictures/Wallpapers".into(), current: None };
    let note = PictureEvent::Note("No directory ~/Pictures/Wallpapers: set `wallpapers` in hub.toml".into());
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, room, vec![none, note]);
}

fn hub_pictures_busy(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, room, vec![fake_pictures(), PictureEvent::Busy]);
}

fn hub_pictures_failed(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let failed = PictureEvent::Failed("theme.toml has a mistake in it, so it was left as it is".into());
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, room, vec![fake_pictures(), failed]);
}

fn hub_pictures_folder(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let (rect, scale) = lone_column(ui);
    let mut pictures = Pictures::default();
    pictures.got(fake_pictures());
    pictures.panel(deskkit::nav::Direction::Right);
    let ctx = ui.ctx().clone();
    let thumbnail = |path: &std::path::Path| Some(landscape(&ctx, &mut st.covers, fake_hash(&path.to_string_lossy())));
    pictures.show(ui, rect, scale, scale, &Default::default(), true, cx.pointed, false, thumbnail);
}

fn hub_pictures_small(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let note = pictures::overridden(&["lock.toml"]).map(PictureEvent::Note);
    let room = small_card(ui);
    lone_pictures(ui, st, cx, room, [Some(fake_pictures()), note].into_iter().flatten().collect());
}

/// A stand-in for a picture's small copy, of its shape: kept beside the covers, under numbers of its own.
fn landscape(ctx: &egui::Context, cache: &mut HashMap<u64, TextureHandle>, seed: u64) -> TextureHandle {
    let load = || {
        let (width, height) = (160_u16, 100_u16);
        let shade = |x: u16, y: u16| {
            let far = |shift: u32| ((seed >> shift) % 90) as u16;
            let hill = y > 55 + (x * (1 + far(3) % 3) + far(9)) % 60 / 3;
            let dim = if hill { 3 } else { 1 };
            let part = |base: u16| ((base + y / 2) / dim) as u8;
            egui::Color32::from_rgb(part(40 + far(0)), part(40 + far(16)), part(60 + far(24)))
        };
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| shade(x, y))).collect();
        let image = egui::ColorImage::new([width.into(), height.into()], pixels);
        ctx.load_texture("landscape", image, egui::TextureOptions::LINEAR)
    };
    cache.entry(seed).or_insert_with(load).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every specimen draws in a small, a wide and a tall page without panicking.
    #[test]
    fn every_specimen_draws_at_any_size() {
        for (w, h) in [(320.0, 200.0), (1600.0, 900.0), (500.0, 1200.0)] {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h)));
            for specimen in ALL {
                let ctx = egui::Context::default();
                let mut state = State::default();
                let input = egui::RawInput { screen_rect, ..Default::default() };
                let mut output = ctx.run_ui(input, |ui| (specimen.show)(ui, &mut state, &Default::default()));
                output.textures_delta.clear();
            }
        }
    }
}
