//! The hub's interface: the time and the machine at the side (`deskkit::monitor`), the applications as a grid in the
//! rest, split by `deskkit::hub`. The grid works as the player's albums do: the search field and the sort guide open
//! above it, and the keybinds take the side's place.
//! Nothing here knows about Wayland: it is given egui input and says which app to launch.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use deskkit::{
    hub, items,
    keys::Keymap,
    monitor,
    prompt::{INVERT, Prompt},
    routing,
    system::{History, ProcessOrder, Reading, Sampler, Status},
    widgets::entry,
};
use egui::{Context, TextureHandle, TextureOptions, Ui};

use crate::{
    apps::{self, App},
    clock::Local,
    icons::{self, Lookup},
    status::Watch,
};

/// How often the stats are read.
const STATS_EVERY: Duration = Duration::from_secs(2);
/// An order of the applications.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sort {
    Name,
    /// The newest installed first.
    New,
    Random,
}

/// The orders as (order, sort letter, name), in the order the sort guide shows them.
const SORTS: [(Sort, char, &str); 3] =
    [(Sort::Name, 'a', "name"), (Sort::New, 'n', "new"), (Sort::Random, 'r', "random")];

/// The orders of the machine's processes, picked in the same guide.
const PROCESS_SORTS: [(ProcessOrder, char, &str); 2] =
    [(ProcessOrder::Cpu, 'c', "tasks by cpu"), (ProcessOrder::Memory, 'm', "tasks by memory")];

pub struct Hub {
    apps: Vec<App>,
    keys: Keymap,
    /// The search, the sort list and the highlighted result.
    prompt: Prompt,
    /// The order of the grid while nothing is searched for.
    sort: Sort,
    /// That order is inverted.
    reverse: bool,
    /// What the machine's processes are listed by.
    process_order: ProcessOrder,
    /// Picks the order of the random sort.
    seed: u64,
    /// The keybinds list is open.
    help: bool,
    launch: Option<usize>,
    time: Local,
    reading: Reading,
    history: History,
    sampler: Sampler,
    read_at: Instant,
    status: Status,
    watch: Watch,
    lookup: Lookup,
    textures: HashMap<String, Option<TextureHandle>>,
    /// Pixel size icons are rendered for: that of the sharpest screen drawn so far.
    icon_px: u32,
    /// The pointer has just arrived over the hub: where it rests is not a move.
    arrived: bool,
}

impl Hub {
    /// `ctx` is asked to repaint when a reading taken on the side has come.
    pub fn new(ctx: &Context) -> Self {
        let ctx = ctx.clone();
        let apps = apps::load();
        let mut sampler = Sampler::default();
        // The first reading only sets the CPU counters.
        sampler.read();
        let mut hub = Self {
            apps,
            keys: Keymap::default(),
            prompt: fresh(),
            sort: Sort::Name,
            reverse: false,
            process_order: ProcessOrder::default(),
            seed: 0,
            help: false,
            launch: None,
            time: Local::now(),
            reading: Reading::default(),
            history: History::default(),
            sampler,
            read_at: Instant::now() - STATS_EVERY,
            status: Status::default(),
            watch: Watch::new(move || ctx.request_repaint()),
            lookup: Lookup::new(),
            textures: HashMap::new(),
            icon_px: hub::ICON as u32,
            arrived: false,
        };
        hub.tick(true);
        hub
    }

    /// The hub got the keyboard (it was shown): a fresh search, the first application highlighted. The applications are listed again.
    pub fn shown(&mut self) {
        self.apps = apps::load();
        self.restart();
    }

    /// The pointer came over the hub. It may have been resting there all along (the windows were hidden under it), so
    /// this first position does not take the highlight.
    pub fn pointer_entered(&mut self) {
        self.arrived = true;
    }

    /// Whether the machine is due to be read again.
    pub fn sample_due(&self) -> bool {
        self.read_at.elapsed() >= STATS_EVERY
    }

    /// Time and stats move on; says whether anything on screen changed. The machine is read only while the hub is
    /// `visible`.
    pub fn tick(&mut self, visible: bool) -> bool {
        let mut changed = false;
        let time = Local::now();
        if time != self.time {
            self.time = time;
            changed = true;
        }
        if visible && self.read_at.elapsed() >= STATS_EVERY {
            self.read_at = Instant::now();
            self.reading = self.sampler.read();
            self.history.push(&self.reading);
            self.watch.ask();
            // The graphs move on with every reading.
            changed = true;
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

    /// Back to an empty search at the top of the grid. The order stays.
    fn restart(&mut self) {
        self.prompt = fresh();
        self.help = false;
    }

    /// Sets the scale icons are rendered for.
    pub fn set_scale(&mut self, scale: f32) {
        let px = (hub::ICON * scale).ceil() as u32;
        if px > self.icon_px {
            self.icon_px = px;
            self.textures.clear();
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(status) = self.watch.take() {
            self.status = status;
        }
        if let Some(letter) = routing::single_list(ui, &self.keys, &mut self.prompt, &mut self.help) {
            self.pick_sort(letter);
        }
        let (time, date) = (self.time.time(), self.time.date());
        let (reading, history, status) = (self.reading.clone(), self.history.clone(), self.status.clone());
        let (help, keys, order) = (self.help, self.keys.clone(), self.process_order);
        let mut picked = None;
        hub::split(
            ui,
            |ui| {
                if help {
                    let sorts: Vec<_> = SORTS
                        .map(|(_, letter, name)| (letter, name))
                        .into_iter()
                        .chain(PROCESS_SORTS.map(|(_, letter, name)| (letter, name)))
                        .collect();
                    hub::keys(ui, &routing::single_list_help(&keys, &sorts));
                } else {
                    let shown = monitor::Shown { reading: &reading, history: &history, status: &status, order };
                    picked = monitor::show(ui, monitor::Time { time: &time, date: &date }, shown);
                }
            },
            |ui| self.apps_page(ui),
        );
        if let Some(order) = picked {
            self.process_order = order;
            ui.ctx().request_repaint();
        }
    }

    /// The search field or the sort guide while open, and under it the applications as tiles.
    fn apps_page(&mut self, ui: &mut Ui) {
        let sorts: Vec<_> = SORTS
            .iter()
            .map(|&(sort, letter, name)| entry(&letter.to_string(), name, sort == self.sort))
            .chain([entry(&INVERT.to_string(), "invert", self.reverse)])
            .chain(
                PROCESS_SORTS
                    .iter()
                    .map(|&(order, letter, name)| entry(&letter.to_string(), name, order == self.process_order)),
            )
            .collect();
        let prompt = &mut self.prompt;
        if let Some(letter) = hub::head(ui, |ui| prompt.controls(ui, "hub", &sorts, true)) {
            self.pick_sort(letter);
        }
        let results = self.results();
        let pointed = deskkit::focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        let ctx = ui.ctx().clone();
        let Self { apps, prompt, lookup, textures, icon_px, .. } = self;
        // Esc drops the highlight.
        let focused = prompt.item;
        let picked = items::grid(ui, prompt, focused, pointed, results.len(), &hub::TILES, |ui, i, fit, lit| {
            let app = &apps[results[i]];
            let icon = icon(&ctx, lookup, textures, *icon_px, app);
            hub::app_tile(ui, fit, lit, &app.name, icon)
        });
        if let Some(&app) = picked.and_then(|i| results.get(i)) {
            self.launch = Some(app);
            self.prompt.close_after_play();
        }
    }

    /// The applications listed: the search's matches, best first, or all of them in the chosen order.
    fn results(&self) -> Vec<usize> {
        let mut results = apps::search(&self.apps, &self.prompt.query);
        if !self.prompt.searching() {
            match self.sort {
                Sort::Name => {}
                Sort::New => results.sort_by_key(|&i| std::cmp::Reverse(self.apps[i].added)),
                Sort::Random => results.sort_by_key(|&i| {
                    let mut hasher = DefaultHasher::new();
                    (self.seed, &self.apps[i].id).hash(&mut hasher);
                    hasher.finish()
                }),
            }
            if self.reverse {
                results.reverse();
            }
        }
        results
    }

    /// A letter of the sort guide: inverts the order, or sorts anew, not inverted (a random order is shuffled again each
    /// time). Closes the guide.
    fn pick_sort(&mut self, letter: char) {
        if letter == INVERT {
            self.reverse = !self.reverse;
        } else if let Some(&(sort, ..)) = SORTS.iter().find(|s| s.1 == letter) {
            let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
            (self.sort, self.reverse, self.seed) = (sort, false, seed);
        } else if let Some(&(order, ..)) = PROCESS_SORTS.iter().find(|s| s.1 == letter) {
            self.process_order = order;
        } else {
            return;
        }
        self.prompt.done_sorting();
    }
}

/// The prompt of a shown hub: the search is open and being typed (a launcher is typed into first; the one difference from
/// the player's albums), the first application highlighted, at the top of the grid.
fn fresh() -> Prompt {
    let mut prompt = Prompt::lit();
    prompt.open_search();
    prompt.top = true;
    prompt
}

/// The texture of the app's icon, loaded once.
fn icon<'a>(
    ctx: &Context,
    lookup: &Lookup,
    textures: &'a mut HashMap<String, Option<TextureHandle>>,
    px: u32,
    app: &App,
) -> Option<&'a TextureHandle> {
    textures
        .entry(app.icon.clone())
        .or_insert_with(|| {
            let picture = icons::load(&lookup.find(&app.icon, px)?, px)?;
            let image = egui::ColorImage::from_rgba_premultiplied(picture.size, &picture.rgba);
            Some(ctx.load_texture(format!("icon-{}", app.icon), image, TextureOptions::LINEAR))
        })
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskkit::theme::quiet;
    use egui::{Event, Key, Pos2, RawInput, Rect, Shape, vec2};

    /// One frame of a 900x600 screen; says where a tile is marked as highlighted.
    fn frame(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Option<Pos2> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0)));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| hub.show(ui));
        output.textures_delta.clear();
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == quiet::PLATE => Some(r.rect.min),
            _ => None,
        })
    }

    /// One frame with `key` pressed.
    fn press(ctx: &Context, hub: &mut Hub, key: Key) -> Option<Pos2> {
        let modifiers = Default::default();
        let event = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        frame(ctx, hub, vec![event])
    }

    /// A hub with `n` apps named `a`, `b`, ...
    fn hub_of(n: u8) -> Hub {
        let mut hub = Hub::new(&Context::default());
        let app = |name: String| App {
            id: name.clone(),
            name,
            description: String::new(),
            keywords: String::new(),
            icon: String::new(),
            exec: "true".into(),
            terminal: false,
            added: 0,
        };
        hub.apps = (0..n).map(|i| app(char::from(b'a' + i).to_string())).collect();
        hub
    }

    fn launched(hub: &mut Hub) -> Option<String> {
        hub.take_launch().map(|a| a.name)
    }

    #[test]
    fn the_search_is_open_at_first_and_the_sort_opens_by_its_key() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        assert!(hub.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::L);
        assert_eq!(hub.prompt.selected, 1);
        press(&ctx, &mut hub, Key::F);
        assert!(hub.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::I);
        assert_eq!(hub.results(), vec![2, 1, 0]);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(launched(&mut hub), Some("c".into()));
    }

    #[test]
    fn the_sort_guide_also_orders_the_processes() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::M);
        assert_eq!(hub.process_order, ProcessOrder::Memory);
        assert_eq!(hub.results(), vec![0, 1, 2]);
    }

    #[test]
    fn new_applications_come_first() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        (hub.apps[0].added, hub.apps[1].added, hub.apps[2].added) = (1, 3, 2);
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::N);
        assert_eq!(hub.results(), vec![1, 2, 0]);
    }

    #[test]
    fn the_keys_move_over_the_grid_in_all_four_directions() {
        // 900 pt leave the apps' page two columns of tiles.
        let (ctx, mut hub) = (Context::default(), hub_of(20));
        press(&ctx, &mut hub, Key::Escape);
        let mut after = |key| {
            press(&ctx, &mut hub, key);
            hub.prompt.selected
        };
        assert_eq!([Key::L, Key::K, Key::J, Key::I].map(&mut after), [1, 3, 2, 0]);
        let arrows = [Key::ArrowRight, Key::ArrowDown, Key::ArrowLeft, Key::ArrowUp];
        assert_eq!(arrows.map(&mut after), [1, 3, 2, 0]);
        // While typing too: the letters are typed, the arrows move.
        press(&ctx, &mut hub, Key::F);
        for (key, at) in arrows.into_iter().zip([1, 3, 2, 0]) {
            press(&ctx, &mut hub, key);
            assert_eq!(hub.prompt.selected, at);
        }
    }

    #[test]
    fn escape_drops_the_highlight_from_the_screen() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        assert!(frame(&ctx, &mut hub, Vec::new()).is_some());
        // The empty search closes, then the highlight goes.
        assert!(press(&ctx, &mut hub, Key::Escape).is_some());
        assert_eq!(press(&ctx, &mut hub, Key::Escape), None);
        // Enter only brings it back.
        assert!(press(&ctx, &mut hub, Key::Enter).is_some());
        assert_eq!(launched(&mut hub), None);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(launched(&mut hub), Some("a".into()));
    }

    #[test]
    fn a_resting_pointer_does_not_take_the_highlight() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        let first = frame(&ctx, &mut hub, Vec::new()).unwrap();
        // Over the second tile.
        let at = first + vec2(200.0, 20.0);
        hub.pointer_entered();
        frame(&ctx, &mut hub, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut hub, Vec::new());
        assert_eq!(hub.prompt.selected, 0);
        frame(&ctx, &mut hub, vec![Event::PointerMoved(at + vec2(1.0, 0.0))]);
        assert_eq!(hub.prompt.selected, 1);
    }
}
