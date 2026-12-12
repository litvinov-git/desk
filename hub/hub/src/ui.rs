//! The hub's interface: the search with its results, the clock and the stats, in one of deskkit's arrangements.
//! Nothing here knows about Wayland: it is given egui input and says which app to launch.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use deskkit::{
    hub::{self, Arrangement, Result as Row, Stat},
    items,
    keys::Keymap,
    prompt::{INVERT, Prompt},
    routing,
    system::{self, Reading, Sampler},
    widgets::{self, entry},
};
use egui::{Context, Event, TextStyle, TextureHandle, TextureOptions, Ui};

use crate::{
    apps::{self, App},
    clock::Local,
    icons::{self, Lookup},
};

/// How often the stats are read.
const STATS_EVERY: Duration = Duration::from_secs(2);
/// The orders of the applications, as (sort letter, name).
const SORTS: [(char, &str); 1] = [('n', "name")];

pub struct Hub {
    apps: Vec<App>,
    arrangement: Arrangement,
    keys: Keymap,
    /// The search, the sort list and the highlighted result.
    prompt: Prompt,
    /// The applications are listed backwards.
    reverse: bool,
    /// The keybinds list is open.
    help: bool,
    launch: Option<usize>,
    time: Local,
    reading: Reading,
    sampler: Sampler,
    read_at: Instant,
    lookup: Lookup,
    textures: HashMap<String, Option<TextureHandle>>,
    /// Pixel size icons are rendered for.
    icon_px: u32,
}

impl Hub {
    pub fn new(arrangement: Arrangement) -> Self {
        let apps = apps::load();
        let mut sampler = Sampler::default();
        // The first reading only sets the CPU counters.
        sampler.read();
        let mut hub = Self {
            apps,
            arrangement,
            keys: Keymap::default(),
            prompt: fresh(),
            reverse: false,
            help: false,
            launch: None,
            time: Local::now(),
            reading: Reading { cpu: 0.0, ram_used: 0, ram_total: 0, battery: None },
            sampler,
            read_at: Instant::now() - STATS_EVERY,
            lookup: Lookup::new(),
            textures: HashMap::new(),
            icon_px: 32,
        };
        hub.tick();
        hub
    }

    /// The hub got the keyboard (it was shown): a fresh search. The applications are listed again.
    pub fn shown(&mut self) {
        self.apps = apps::load();
        self.restart();
    }

    /// Time and stats move on; says whether anything on screen changed.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        let time = Local::now();
        if time != self.time {
            self.time = time;
            changed = true;
        }
        if self.read_at.elapsed() >= STATS_EVERY {
            self.read_at = Instant::now();
            let reading = self.sampler.read();
            changed |= stats_text(&reading) != stats_text(&self.reading);
            self.reading = reading;
        }
        changed
    }

    /// The app asked to be started, once.
    pub fn take_launch(&mut self) -> Option<App> {
        let index = self.launch.take()?;
        let app = self.apps.get(index)?.clone();
        self.restart();
        Some(app)
    }

    /// Back to an empty search being typed. The order stays.
    fn restart(&mut self) {
        self.prompt = fresh();
        self.help = false;
    }

    /// Sets the scale icons are rendered for.
    pub fn set_scale(&mut self, scale: f32) {
        let px = (deskkit::hub::ICON * scale).ceil() as u32;
        if px != self.icon_px {
            self.icon_px = px;
            self.textures.clear();
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(letter) = routing::single_list(ui, &self.keys, &mut self.prompt, &mut self.help) {
            self.sort(letter);
        }
        let area = ui.available_rect_before_wrap();
        let slots = hub::slots(self.arrangement, area);
        let (clock, stats) = ((self.time.time(), self.time.date()), stats_list(&self.reading));
        hub::place(ui, slots.clock, |ui| hub::clock(ui, &clock.0, &clock.1, slots.clock_align));
        hub::place(ui, slots.stats, |ui| {
            let list: Vec<Stat<'_>> =
                stats.iter().map(|(label, value, fraction)| Stat { label, value, fraction: *fraction }).collect();
            hub::stats(ui, &list, self.reading.battery, slots.stats_align);
        });
        let ctx = ui.ctx().clone();
        hub::place(ui, slots.search, |ui| self.search(ui, &ctx));
    }

    /// The search field or the sort list, and under it the results or the keybinds.
    fn search(&mut self, ui: &mut Ui, ctx: &Context) {
        let sorts: Vec<_> = SORTS
            .iter()
            .map(|(letter, name)| entry(&letter.to_string(), name, true))
            .chain([entry(&INVERT.to_string(), "invert", self.reverse)])
            .collect();
        if let Some(letter) = self.prompt.controls(ui, "hub", &sorts, true) {
            self.sort(letter);
        }
        ui.add_space(4.0);
        if self.help {
            let size = TextStyle::Body.resolve(ui.style()).size;
            widgets::list(ui, &routing::single_list_help(&self.keys, &SORTS), size, true);
            return;
        }
        let results = self.results();
        let pointed = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::PointerMoved(_))));
        let size = hub::result_text(ctx);
        let Self { apps, prompt, lookup, textures, icon_px, .. } = self;
        let picked = items::list(ui, prompt, true, pointed, results.len(), size, |ui, i, lit| {
            let app = &apps[results[i]];
            let icon = icon(ctx, lookup, textures, *icon_px, app);
            hub::result_row(ui, &Row { name: &app.name, description: &app.description, icon }, lit)
        });
        if let Some(&app) = picked.and_then(|i| results.get(i)) {
            self.launch = Some(app);
        }
    }

    /// The applications listed: the search's matches, best first, or all of them in the chosen order.
    fn results(&self) -> Vec<usize> {
        let mut results = apps::search(&self.apps, &self.prompt.query);
        if self.reverse && !self.prompt.searching() {
            results.reverse();
        }
        results
    }

    /// A letter of the sort list.
    fn sort(&mut self, letter: char) {
        if letter == INVERT {
            self.reverse = !self.reverse;
        } else if SORTS.iter().any(|(l, _)| *l == letter) {
            self.reverse = false;
        } else {
            return;
        }
        self.prompt.done_sorting();
    }
}

/// The prompt of a shown hub: the search is open and the first result highlighted.
fn fresh() -> Prompt {
    let mut prompt = Prompt::lit();
    prompt.open_search();
    prompt
}

/// The texture of the app's icon, loaded once.
fn icon(
    ctx: &Context,
    lookup: &Lookup,
    textures: &mut HashMap<String, Option<TextureHandle>>,
    px: u32,
    app: &App,
) -> Option<egui::TextureId> {
    textures
        .entry(app.icon.clone())
        .or_insert_with(|| {
            let picture = icons::load(&lookup.find(&app.icon, px)?, px)?;
            let image = egui::ColorImage::from_rgba_premultiplied(picture.size, &picture.rgba);
            Some(ctx.load_texture(format!("icon-{}", app.icon), image, TextureOptions::LINEAR))
        })
        .as_ref()
        .map(|t| t.id())
}

/// Label, value and fill of each stat.
fn stats_list(r: &Reading) -> [(&'static str, String, f32); 2] {
    let ram = if r.ram_total == 0 { 0.0 } else { r.ram_used as f32 / r.ram_total as f32 };
    [("CPU", format!("{:.0}%", r.cpu * 100.0), r.cpu), ("RAM", system::human(r.ram_used), ram)]
}

/// What the stats read as, to see whether a new reading changes anything on screen.
fn stats_text(r: &Reading) -> impl PartialEq {
    (stats_list(r).map(|(_, value, fill)| (value, (fill * 48.0) as u32)), r.battery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, RawInput};

    /// One frame with `key` pressed.
    fn press(ctx: &Context, hub: &mut Hub, key: Key) {
        let modifiers = Default::default();
        let event = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0)));
        let input = RawInput { screen_rect, events: vec![event], ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| hub.show(ui));
        output.textures_delta.clear();
    }

    #[test]
    fn escape_leaves_the_search_for_the_motion_keys_and_f_goes_back() {
        let ctx = Context::default();
        let mut hub = Hub::new(Arrangement::Centred);
        let app = |name: &str| App {
            id: name.into(),
            name: name.into(),
            description: String::new(),
            keywords: String::new(),
            icon: String::new(),
            exec: "true".into(),
            terminal: false,
        };
        hub.apps = vec![app("a"), app("b"), app("c")];
        assert!(hub.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::K);
        assert_eq!((hub.prompt.takes_text(), hub.prompt.selected), (false, 1));
        press(&ctx, &mut hub, Key::F);
        assert!(hub.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::I);
        assert_eq!(hub.results(), vec![2, 1, 0]);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(hub.take_launch().map(|a| a.name), Some("c".into()));
    }
}
