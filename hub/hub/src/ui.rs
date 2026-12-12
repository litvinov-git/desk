//! The hub's interface: the search with its results, the clock and the stats, in one of deskkit's arrangements.
//! Nothing here knows about Wayland: it is given egui input and says which app to launch.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use deskkit::hub::{self, Arrangement, RESULT_H, Result as Row, Stat};
use egui::{Context, Key, Modifiers, TextureHandle, TextureOptions, Ui};
use fastframe_ui::Input;

use crate::{
    apps::{self, App},
    clock::Local,
    icons::{self, Lookup},
    sysinfo::{self, Reading, Sampler},
};

/// How often the stats are read.
const STATS_EVERY: Duration = Duration::from_secs(2);

pub struct Hub {
    apps: Vec<App>,
    arrangement: Arrangement,
    query: String,
    results: Vec<usize>,
    selected: usize,
    focus_field: bool,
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
            results: (0..apps.len()).collect(),
            apps,
            arrangement,
            query: String::new(),
            selected: 0,
            focus_field: true,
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
        self.query.clear();
        self.refilter();
        self.focus_field = true;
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
        self.query.clear();
        self.refilter();
        Some(app)
    }

    fn refilter(&mut self) {
        self.results = apps::search(&self.apps, &self.query);
        self.selected = 0;
    }

    /// Sets the scale icons are rendered for.
    pub fn set_scale(&mut self, scale: f32) {
        let px = (deskkit::hub::ICON * scale).ceil() as u32;
        if px != self.icon_px {
            self.icon_px = px;
            self.textures.clear();
        }
    }

    fn icon(&mut self, ctx: &Context, app: &App) -> Option<egui::TextureId> {
        let px = self.icon_px;
        let lookup = &self.lookup;
        self.textures
            .entry(app.icon.clone())
            .or_insert_with(|| {
                let picture = icons::load(&lookup.find(&app.icon, px)?, px)?;
                let image = egui::ColorImage::from_rgba_premultiplied(picture.size, &picture.rgba);
                Some(ctx.load_texture(format!("icon-{}", app.icon), image, TextureOptions::LINEAR))
            })
            .as_ref()
            .map(|t| t.id())
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.keys(ui);
        let area = ui.available_rect_before_wrap();
        let slots = hub::slots(self.arrangement, area);
        let (clock, stats) = ((self.time.time(), self.time.date()), stats_list(&self.reading));
        hub::place(ui, slots.clock, |ui| hub::clock(ui, &clock.0, &clock.1, slots.clock_align));
        hub::place(ui, slots.stats, |ui| {
            let list: Vec<Stat<'_>> =
                stats.iter().map(|(label, value, fraction)| Stat { label, value, fraction: *fraction }).collect();
            hub::stats(ui, &list, slots.stats_align);
        });
        let ctx = ui.ctx().clone();
        hub::place(ui, slots.search, |ui| self.search(ui, &ctx));
    }

    /// The arrow keys, Tab and Enter, before the field sees them.
    fn keys(&mut self, ui: &mut Ui) {
        let last = self.results.len().saturating_sub(1);
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::NONE, Key::Tab) {
                self.selected = (self.selected + 1).min(last);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) || i.consume_key(Modifiers::SHIFT, Key::Tab) {
                self.selected = self.selected.saturating_sub(1);
            }
            if i.consume_key(Modifiers::NONE, Key::Enter)
                && let Some(&app) = self.results.get(self.selected)
            {
                self.launch = Some(app);
            }
        });
    }

    fn search(&mut self, ui: &mut Ui, ctx: &Context) {
        let before = self.query.clone();
        let mut focus = std::mem::take(&mut self.focus_field);
        deskkit::widgets::field(ui, Input::search(&mut self.query), egui::Id::unique("hub-search"), &mut focus);
        if self.query != before {
            self.refilter();
        }
        ui.add_space(8.0);
        let rows = ((ui.available_height() / RESULT_H) as usize).max(1);
        // The visible rows follow the selection.
        let first = (self.selected + 1).saturating_sub(rows);
        let pointer_moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let shown: Vec<usize> = self.results.iter().copied().skip(first).take(rows).collect();
        for (n, index) in shown.into_iter().enumerate() {
            let app = self.apps[index].clone();
            let icon = self.icon(ctx, &app);
            let row = Row { name: &app.name, description: &app.description, icon };
            let response = hub::result_row(ui, &row, first + n == self.selected);
            if response.hovered() && pointer_moved {
                self.selected = first + n;
            }
            if response.clicked() {
                self.launch = Some(index);
            }
        }
    }
}

/// Label, value and fill of each stat; a battery only where there is one.
fn stats_list(r: &Reading) -> Vec<(String, String, f32)> {
    let ram = if r.ram_total == 0 { 0.0 } else { r.ram_used as f32 / r.ram_total as f32 };
    let mut list = vec![
        ("CPU".to_string(), format!("{:.0}%", r.cpu * 100.0), r.cpu),
        ("RAM".to_string(), sysinfo::human(r.ram_used), ram),
    ];
    if let Some((level, charging)) = r.battery {
        let value = if charging { format!("{level}% +") } else { format!("{level}%") };
        list.push(("BAT".to_string(), value, level as f32 / 100.0));
    }
    list
}

/// What the stats read as, to see whether a new reading changes anything on screen.
fn stats_text(r: &Reading) -> Vec<(String, String, u32)> {
    stats_list(r).into_iter().map(|(a, b, f)| (a, b, (f * 48.0) as u32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_battery_is_shown_only_when_there_is_one() {
        let mut r = Reading { cpu: 0.5, ram_used: 2 * 1024 * 1024, ram_total: 8 * 1024 * 1024, battery: None };
        assert_eq!(stats_list(&r).len(), 2);
        r.battery = Some((80, true));
        let list = stats_list(&r);
        assert_eq!((list[2].1.as_str(), list[0].1.as_str(), list[1].1.as_str()), ("80% +", "50%", "2.0 GB"));
    }
}
