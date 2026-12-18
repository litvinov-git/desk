//! The components of the player on fake data, each in the states that tend to break a layout: short, long, empty. Add a
//! specimen here and it shows up in the window (`gallery`) and in the screenshots (`gallery --shot NAME`). The ones with
//! a list or a grid have a prompt, so the window's keys (search, sort, move, Enter) work on them as they do in the player.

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
    hub::Place,
    image::{self, Picture},
    items, layout, lock, mini, monitor,
    networks::{
        Connectivity, Device as NetDevice, Event as NetworkEvent, Field, Ip, IpField, Item as NetworkItem,
        Kind as NetKind, Network, Networks, Overview, Profile, Saved, Verb,
    },
    outputs::{Event as OutputEvent, Output, Outputs, Profile as CardProfile},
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

mod bluetooth_card;
mod clips;
mod hub_card;
mod machine;
mod mini_hub;
mod networks;
mod notifications;
mod player;
mod screens;
mod sound;
mod wallpaper_card;
mod windows;

use bluetooth_card::*;
use clips::*;
use hub_card::*;
use machine::*;
use mini_hub::*;
use networks::*;
use notifications::*;
use player::*;
use screens::*;
use sound::*;
use wallpaper_card::*;
use windows::*;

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
    tasks: [Tasks; 8],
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
    /// The wallpaper's cards, by specimen: kept, as the app keeps its one, since a list that comes again scrolls again.
    cards: HashMap<&'static str, Pictures>,
}

impl Default for State {
    fn default() -> Self {
        let on = Prompt::lit;
        Self {
            query: String::new(),
            apps: {
                // As the hub opens: the search typed into at once, its field hidden until it takes a letter.
                let mut apps = on();
                apps.type_at_once();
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
            cards: HashMap::new(),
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
    Specimen { name: "system stats low", show: system_stats_low, keys: None },
    Specimen { name: "hub", show: hub_page, keys: Some(APPS_KEYS) },
    Specimen { name: "hub search", show: hub_search, keys: Some(APPS_KEYS) },
    Specimen { name: "hub command", show: hub_command, keys: None },
    Specimen { name: "hub processes", show: hub_with_processes, keys: None },
    Specimen { name: "hub actions", show: hub_actions, keys: None },
    Specimen { name: "hub actions nothing", show: hub_actions_nothing, keys: None },
    Specimen { name: "hub networks", show: hub_networks, keys: None },
    Specimen { name: "hub networks listing", show: hub_networks_listing, keys: None },
    Specimen { name: "hub networks password", show: hub_networks_password, keys: None },
    Specimen { name: "hub networks rejected", show: hub_networks_rejected, keys: None },
    Specimen { name: "hub networks actions", show: hub_networks_actions, keys: None },
    Specimen { name: "hub networks forget", show: hub_networks_forget, keys: None },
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
    Specimen { name: "hub profiles", show: hub_profiles, keys: None },
    Specimen { name: "hub outputs failed", show: hub_outputs_failed, keys: None },
    Specimen { name: "hub outputs empty", show: hub_outputs_empty, keys: None },
    Specimen { name: "hub inputs", show: hub_inputs, keys: None },
    Specimen { name: "mini cores", show: mini_cores, keys: None },
    Specimen { name: "mini cores many", show: mini_cores_many, keys: None },
    Specimen { name: "mini sound", show: mini_sound, keys: None },
    Specimen { name: "mini sound none", show: mini_sound_none, keys: None },
    Specimen { name: "hub windows", show: hub_windows, keys: None },
    Specimen { name: "hub windows search", show: hub_windows_search, keys: None },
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
    Specimen { name: "hub bluetooth visible", show: hub_bluetooth_visible, keys: None },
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
    Specimen { name: "hub mini search", show: hub_mini_search, keys: Some(APPS_KEYS) },
    Specimen { name: "hub mini bare", show: hub_mini_bare, keys: None },
    Specimen { name: "hub mini info", show: hub_mini_info, keys: None },
    Specimen { name: "hub mini info long", show: hub_mini_info_long, keys: None },
    Specimen { name: "hub mini keys", show: hub_mini_keys, keys: None },
    Specimen { name: "hub tasks", show: hub_tasks, keys: None },
    Specimen { name: "hub tasks search", show: hub_tasks_search, keys: None },
    Specimen { name: "hub tasks typing", show: hub_tasks_typing, keys: None },
    Specimen { name: "hub tasks sort", show: hub_tasks_sort, keys: None },
    Specimen { name: "hub tasks actions", show: hub_tasks_actions, keys: None },
    Specimen { name: "hub tasks failed", show: hub_tasks_failed, keys: None },
    Specimen { name: "hub tasks libraries", show: hub_tasks_libraries, keys: None },
    Specimen { name: "hub tasks libraries reading", show: hub_tasks_libraries_reading, keys: None },
    Specimen { name: "notification popup", show: notification_popup, keys: None },
    Specimen { name: "notification stack", show: notification_stack, keys: None },
    Specimen { name: "notification stack one", show: notification_stack_one, keys: None },
    Specimen { name: "notification level", show: notification_level, keys: None },
    Specimen { name: "notification center", show: notification_center, keys: None },
    Specimen { name: "notification center selected", show: notification_center_selected, keys: None },
    Specimen { name: "notification center critical", show: notification_center_critical, keys: None },
    Specimen { name: "notification center away", show: notification_center_away, keys: None },
    Specimen { name: "notification center long", show: notification_center_long, keys: None },
    Specimen { name: "notification center dnd", show: notification_center_dnd, keys: None },
    Specimen { name: "notification center search", show: notification_center_search, keys: None },
    Specimen { name: "notification center typed", show: notification_center_typed, keys: None },
    Specimen { name: "notification center nothing found", show: notification_center_nothing, keys: None },
    Specimen { name: "notification center clear", show: notification_center_clear, keys: None },
    Specimen { name: "notification center empty", show: notification_center_empty, keys: None },
    Specimen { name: "notification center listing", show: notification_center_listing, keys: None },
    Specimen { name: "notification center off", show: notification_center_off, keys: None },
    Specimen { name: "hub notifications", show: hub_notifications, keys: None },
    Specimen { name: "hub notifications processes", show: hub_notifications_processes, keys: None },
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
