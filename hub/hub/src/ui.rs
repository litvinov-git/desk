//! The hub's interface, three columns of cards (`deskkit::hub`): the time and the machine (`deskkit::monitor`), the
//! applications as a list, and the processes (`deskkit::tasks`). The apps and the processes are searched and sorted each
//! in their own card; Shift + a motion key, or the pointer, moves the focus between the two. The keybinds take the
//! machine's place. Nothing here knows about Wayland: it is given egui input, says which app to launch and asks the
//! status thread for what a slider was moved to.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use deskkit::{
    focus::{self, Regions},
    hub, items,
    keys::Keymap,
    monitor::{self, Set},
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    system::{self, History, Reading, Sampler, Status},
    tasks::{Act, Signal, Tasks},
    theme,
};
use egui::{Context, Event, TextureHandle, TextureOptions, Ui};

use crate::{
    apps::{self, App},
    clock::Local,
    icons::{self, Lookup},
    status::Watch,
    usage::Usage,
};

/// How often the stats are read.
const STATS_EVERY: Duration = Duration::from_secs(2);
/// How soon the processes are read again after one was told to end.
const AFTER_ACT: Duration = Duration::from_millis(300);
/// The columns that take the keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    Apps,
    Tasks,
}

/// An order of the applications.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sort {
    Name,
    /// The newest installed first.
    New,
    /// The most launched from the hub first.
    Used,
}

/// The orders as (order, sort letter, name, what its chip says), in the order of the chips.
const SORTS: [(Sort, char, &str, &str); 3] =
    [(Sort::Name, 'a', "name", "A–Z"), (Sort::New, 'n', "new", "New"), (Sort::Used, 'u', "used", "Used")];

pub struct Hub {
    apps: Vec<App>,
    keys: Keymap,
    /// The search, the sort list and the highlighted result.
    prompt: Prompt,
    /// The order of the grid while nothing is searched for.
    sort: Sort,
    /// That order is inverted.
    reverse: bool,
    /// The processes' column.
    tasks: Tasks,
    /// The column with the keys.
    focus: Region,
    /// How often each application has been launched.
    usage: Usage,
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
    /// Pixel size icons are rendered for: that of the largest they were drawn so far.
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
            sort: Sort::Used,
            reverse: false,
            tasks: Tasks::default(),
            focus: Region::Apps,
            usage: Usage::load(),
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
        self.usage.launched(&app.id);
        self.restart();
        Some(app)
    }

    /// Back to an empty search at the top of the apps, which have the keys. The orders stay.
    fn restart(&mut self) {
        self.prompt = fresh();
        self.tasks.reset();
        self.focus = Region::Apps;
        self.help = false;
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(status) = self.watch.take() {
            self.status = status;
        }
        hub::look(ui);
        let columns = hub::columns(ui.max_rect());
        hub::separators(ui, &columns);
        // The list follows the UI zoom, the cards do not.
        let unit = columns.scale * ui.ctx().zoom_factor();
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(columns.apps));
        match columns.tasks {
            Some(rect) => regions.add(Region::Tasks, focus::area(rect)),
            None => self.focus = Region::Apps,
        }
        self.pointer(ui, &regions);
        if let Some(act) = self.keys_in(ui, &regions) {
            self.carry_out(act);
        }

        if self.help {
            let sorts = SORTS.map(|(_, letter, name, _)| (letter, name));
            hub::keys(ui, columns.machine.unwrap_or(columns.apps), columns.scale, &self.keys, &sorts);
        } else if let Some(rect) = columns.machine {
            let (time, date) = (self.time.time(), self.time.date());
            let shown = monitor::Shown { reading: &self.reading, history: &self.history, status: &self.status };
            let time = monitor::Time { time: &time, date: &date };
            if let Some(set) = monitor::show(ui, rect, columns.scale, time, shown) {
                self.set(set);
                ui.ctx().request_repaint();
            }
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        if !(self.help && columns.machine.is_none()) {
            self.apps_card(ui, columns.apps, columns.scale, unit, pointed);
        }
        if let Some(rect) = columns.tasks {
            let focused = self.focus == Region::Tasks;
            let help = self.help;
            let act = self.tasks.show(ui, rect, columns.scale, unit, &self.keys, &self.reading, focused, pointed, help);
            if let Some(act) = act {
                self.carry_out(act);
            }
        }
    }

    /// Changes the machine, and shows the change before it is read back.
    fn set(&mut self, set: Set) {
        let status = &mut self.status;
        match set {
            Set::Brightness(level) => status.brightness = Some(level),
            Set::Output(level) => status.output.iter_mut().for_each(|v| v.level = level),
            Set::Input(level) => status.input.iter_mut().for_each(|v| v.level = level),
            Set::MuteOutput => status.output.iter_mut().for_each(|v| v.muted = !v.muted),
            Set::MuteInput => status.input.iter_mut().for_each(|v| v.muted = !v.muted),
        }
        self.watch.set(set);
    }

    /// A click takes the focus to its column; a moving pointer does while no search is being typed.
    fn pointer(&mut self, ui: &Ui, regions: &Regions<Region>) {
        let clicked = ui.input(|i| i.pointer.any_pressed());
        let typing = match self.focus {
            Region::Apps => self.prompt.takes_text(),
            Region::Tasks => self.tasks.prompt.takes_text(),
        };
        let moved = focus::pointed(ui) && !self.arrived && !typing;
        if let Some(region) = focus::under_pointer(ui, clicked || moved, regions) {
            self.focus_on(region);
        }
    }

    fn focus_on(&mut self, region: Region) {
        if region != self.focus {
            self.focus = region;
            self.tasks.leave();
        }
    }

    /// The keys of the frame, each to the column that has the focus when it comes. Returns what was asked to be done to
    /// a process.
    fn keys_in(&mut self, ui: &mut Ui, regions: &Regions<Region>) -> Option<Act> {
        let mut act = None;
        let mut moved = false;
        for event in ui.input(|i| i.events.clone()) {
            if self.help {
                self.help = !routing::closes_help(&self.keys, &event);
                continue;
            }
            // Also while a search is typed: it has no use for capitals, and the columns are a key away.
            if let Some(region) = focus::moved(&event, &self.keys, self.focus, regions) {
                self.focus_on(region);
                moved = true;
                continue;
            }
            match self.focus {
                Region::Apps => match routing::list_event(&self.keys, &event, &mut self.prompt) {
                    Listed::Sort(letter) => self.pick_sort(letter),
                    Listed::Help => self.help = true,
                    Listed::Done | Listed::Options => {}
                },
                Region::Tasks => {
                    let (asked, help) = self.tasks.event(&event, &self.keys);
                    act = asked.or(act);
                    self.help |= help;
                }
            }
        }
        routing::take_used(ui, self.help);
        // The letter that moved the focus is not typed.
        if moved {
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
        }
        act
    }

    /// The search box, the sort chips, and under them the applications as rows.
    fn apps_card(&mut self, ui: &mut Ui, rect: egui::Rect, scale: f32, unit: f32, pointed: bool) {
        let choosing = self.prompt.mode == Mode::Sort;
        let mut chips: Vec<hub::Chip> =
            SORTS.iter().map(|&(sort, letter, _, label)| (letter, label, sort == self.sort)).collect();
        if choosing || self.reverse {
            chips.push((INVERT, "Invert", self.reverse));
        }
        let has_keys = self.focus == Region::Apps;
        let typed = has_keys && self.prompt.takes_text();
        let doing = hub::Doing::of(&self.prompt, has_keys, self.help);
        let (prompt, count) = (&mut self.prompt, self.apps.len());
        let search = |ui: &mut Ui, room, font| {
            prompt.search_box(ui, "hub", room, font, "Search applications…", has_keys);
        };
        let (room, picked) = hub::apps_card(ui, rect, scale, doing, typed, choosing, count, &chips, &self.keys, search);
        if let Some(letter) = picked {
            self.pick_sort(letter);
            ui.ctx().request_repaint();
        }
        let results = self.results();
        let height = hub::row_height(unit);
        let size = height / theme::metrics(ui.ctx()).row;
        let ctx = ui.ctx().clone();
        // Pixels of the largest icon drawn: sharper ones are rendered when it grows.
        let px = (hub::ICON * unit * ctx.pixels_per_point()).ceil() as u32;
        if px > self.icon_px {
            self.icon_px = px;
            self.textures.clear();
        }
        let mut list = hub::list_ui(ui, room, "apps");
        let Self { apps, prompt, lookup, textures, icon_px, .. } = self;
        // Esc drops the highlight.
        let lit = has_keys && prompt.item;
        let picked = items::list(&mut list, prompt, lit, pointed, results.len(), size, |ui, i, lit| {
            let app = &apps[results[i]];
            let icon = icon(&ctx, lookup, textures, *icon_px, app);
            hub::app_row(ui, unit, lit, &app.name, &app.description, icon)
        });
        if let Some(&app) = picked.and_then(|i| results.get(i)) {
            self.launch = Some(app);
            self.prompt.close_after_play();
        }
    }

    /// Ends the process as asked, if it is still the one asked about, and reads the machine again soon.
    fn carry_out(&mut self, act: Act) {
        match end(&act) {
            Ok(()) => self.read_at = Instant::now() - STATS_EVERY + AFTER_ACT,
            Err(err) => self.tasks.fail(format!("{}: {err}", act.target.name)),
        }
    }

    /// The applications listed: the search's matches, best first, or all of them in the chosen order.
    fn results(&self) -> Vec<usize> {
        let mut results = apps::search(&self.apps, &self.prompt.query);
        if !self.prompt.searching() {
            match self.sort {
                Sort::Name => {}
                Sort::New => results.sort_by_key(|&i| std::cmp::Reverse(self.apps[i].added)),
                Sort::Used => results.sort_by_key(|&i| std::cmp::Reverse(self.usage.count(&self.apps[i].id))),
            }
            if self.reverse {
                results.reverse();
            }
        }
        results
    }

    /// A letter of the sort guide: inverts the order, or sorts anew, not inverted. Closes the guide.
    fn pick_sort(&mut self, letter: char) {
        if letter == INVERT {
            self.reverse = !self.reverse;
        } else if let Some(&(sort, ..)) = SORTS.iter().find(|s| s.1 == letter) {
            (self.sort, self.reverse) = (sort, false);
        } else {
            return;
        }
        self.prompt.done_sorting();
    }
}

/// Sends the process its signal. The pid may have been used again since it was asked about, so when it started must
/// still be the same.
fn end(act: &Act) -> std::io::Result<()> {
    let target = &act.target;
    let gone = || std::io::Error::other("it is gone");
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", target.pid)).map_err(|_| gone())?;
    if system::parse_process(&stat).is_none_or(|p| p.started != target.started) {
        return Err(gone());
    }
    // Never a process group (0 and below) or init.
    let pid = libc::pid_t::try_from(target.pid).ok().filter(|&pid| pid > 1).ok_or_else(gone)?;
    let signal = match act.signal {
        Signal::Terminate => libc::SIGTERM,
        Signal::Kill => libc::SIGKILL,
    };
    // Safety: kill takes two numbers and touches no memory of ours.
    if unsafe { libc::kill(pid, signal) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// The prompt of a shown hub: the search is open and being typed (a launcher is typed into first; the one difference from
/// the player's albums), the first application highlighted, at the top of the list.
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
    use deskkit::{system::ProcessOrder, theme::oled};
    use egui::{Event, Key, Pos2, RawInput, Rect, Shape, vec2};

    /// One frame of a 1920x1080 screen; says where the highlight is marked in the apps' column and in the processes'.
    fn marks(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> (Option<Pos2>, Option<Pos2>) {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| hub.show(ui));
        output.textures_delta.clear();
        // A highlighted row is told from the other raised things by its height.
        let mark = |height: f32| {
            output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == oled::RAISE && (r.rect.height() - height).abs() < 0.5 => Some(r.rect.min),
                _ => None,
            })
        };
        (mark(58.0), mark(36.0))
    }

    /// One frame; says where the app highlighted is marked.
    fn frame(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Option<Pos2> {
        marks(ctx, hub, events).0
    }

    /// A press of `key`, with what it types, as the Wayland side reports it.
    fn stroke(key: Key, modifiers: egui::Modifiers, text: &str) -> Vec<Event> {
        let down = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        let typed = (!text.is_empty()).then(|| Event::Text(text.into()));
        [Some(down), typed].into_iter().flatten().collect()
    }

    /// One frame with `key` pressed.
    fn press(ctx: &Context, hub: &mut Hub, key: Key) -> Option<Pos2> {
        frame(ctx, hub, stroke(key, Default::default(), ""))
    }

    /// Shift + `l` or `j`, typing what it would type.
    fn shift(ctx: &Context, hub: &mut Hub, key: Key) {
        frame(ctx, hub, stroke(key, egui::Modifiers::SHIFT, key.name()));
    }

    /// A process of our own to end, and a hub listing it and no other.
    fn hub_with_a_child() -> (Hub, std::process::Child) {
        let child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
        let started = system::parse_process(&stat).unwrap().started;
        let mut hub = hub_of(3);
        hub.reading.processes =
            vec![system::Process { pid: child.id(), started, name: "sleep".into(), cpu: 0.0, memory: 1 }];
        // No reading of the real machine during the test.
        hub.read_at = Instant::now() + Duration::from_secs(600);
        (hub, child)
    }

    fn signal_of(child: &mut std::process::Child) -> Option<i32> {
        use std::os::unix::process::ExitStatusExt;
        child.wait().unwrap().signal()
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
        // Nothing of the user's is read or written.
        hub.usage = Usage::default();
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
        press(&ctx, &mut hub, Key::K);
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
    fn both_searches_are_open_and_the_focused_column_is_typed_into() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, stroke(Key::B, Default::default(), "b"));
        assert_eq!((hub.prompt.query.as_str(), hub.tasks.prompt.query.as_str()), ("b", ""));
        shift(&ctx, &mut hub, Key::L);
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, stroke(Key::Z, Default::default(), "z"));
        assert_eq!((hub.prompt.query.as_str(), hub.tasks.prompt.query.as_str()), ("b", "z"));
    }

    #[test]
    fn shift_moves_between_the_columns_and_each_has_its_own_search_and_sort() {
        let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
        let at = marks(&ctx, &mut hub, Vec::new());
        assert!(at.0.is_some() && at.1.is_none(), "{at:?}");
        // The apps' search is being typed; Shift + L goes over all the same and types nothing.
        shift(&ctx, &mut hub, Key::L);
        assert_eq!((hub.focus, hub.prompt.query.as_str()), (Region::Tasks, ""));
        let at = marks(&ctx, &mut hub, Vec::new());
        assert!(at.0.is_none() && at.1.is_some(), "{at:?}");
        // Their search is being typed at once.
        assert!(hub.tasks.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::C);
        assert_eq!(hub.tasks.order, ProcessOrder::Cpu);
        assert_eq!(hub.sort, Sort::Used);
        press(&ctx, &mut hub, Key::F);
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, stroke(Key::Z, Default::default(), "z"));
        assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", ""));
        assert!(hub.tasks.listed(&hub.reading.processes).is_empty());
        // And back: the apps' search takes the keyboard again, the processes keep theirs.
        shift(&ctx, &mut hub, Key::J);
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, stroke(Key::B, Default::default(), "b"));
        assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", "b"));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_process_is_chosen_and_ended_by_two_keys() {
        for (letter, signal) in [(Key::T, libc::SIGTERM), (Key::X, libc::SIGKILL)] {
            let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
            frame(&ctx, &mut hub, Vec::new());
            shift(&ctx, &mut hub, Key::L);
            press(&ctx, &mut hub, Key::Enter);
            assert_eq!(hub.tasks.asking().map(|t| t.pid), Some(child.id()));
            assert!(child.try_wait().unwrap().is_none());
            press(&ctx, &mut hub, letter);
            assert_eq!(signal_of(&mut child), Some(signal));
            assert_eq!(launched(&mut hub), None);
        }
    }

    #[test]
    fn a_click_on_a_process_takes_the_focus_and_opens_its_actions() {
        let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
        frame(&ctx, &mut hub, Vec::new());
        // The first row of the third column.
        let at = egui::pos2(1400.0, 173.0);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            frame(&ctx, &mut hub, events);
        }
        assert_eq!(hub.focus, Region::Tasks);
        assert_eq!(hub.tasks.asking().map(|t| t.pid), Some(child.id()));
        press(&ctx, &mut hub, Key::Escape);
        assert!(hub.tasks.asking().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn the_apps_and_the_processes_scroll_apart() {
        let (ctx, mut hub) = (Context::default(), hub_of(26));
        hub.reading.processes = (0..60)
            .map(|i| system::Process { pid: 100 + i, name: format!("p{i:02}"), memory: 1, ..Default::default() })
            .collect();
        hub.read_at = Instant::now() + Duration::from_secs(600);
        // Whether the first app and the first process are on the screen.
        let firsts = |hub: &mut Hub, events| {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
            let input = RawInput { screen_rect, events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| hub.show(ui));
            output.textures_delta.clear();
            let drawn = |text: &str| {
                output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == text))
            };
            (drawn("a"), drawn("p00"))
        };
        assert_eq!(firsts(&mut hub, Vec::new()), (true, true));
        for _ in 0..25 {
            firsts(&mut hub, stroke(Key::ArrowDown, Default::default(), ""));
        }
        for _ in 0..30 {
            firsts(&mut hub, Vec::new());
        }
        assert_eq!(firsts(&mut hub, Vec::new()), (false, true), "the apps scrolled alone");
    }

    #[test]
    fn another_process_with_the_same_pid_is_left_alone() {
        let (mut hub, mut child) = hub_with_a_child();
        hub.tasks.ask(&hub.reading.processes[0]);
        let mut target = hub.tasks.asking().unwrap().clone();
        target.started += 1;
        hub.carry_out(Act { target, signal: Signal::Kill });
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn the_most_used_applications_come_first() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        for name in ["c", "b", "c"] {
            hub.usage.launched(name);
        }
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::S);
        press(&ctx, &mut hub, Key::U);
        assert_eq!(hub.results(), vec![2, 1, 0]);
        // A launch counts.
        press(&ctx, &mut hub, Key::K);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!((launched(&mut hub), hub.usage.count("b")), (Some("b".into()), 2));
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
    fn the_keys_move_down_and_up_the_list() {
        let (ctx, mut hub) = (Context::default(), hub_of(20));
        press(&ctx, &mut hub, Key::Escape);
        let mut after = |key| {
            press(&ctx, &mut hub, key);
            hub.prompt.selected
        };
        assert_eq!([Key::K, Key::K, Key::I, Key::ArrowDown, Key::ArrowUp].map(&mut after), [1, 2, 1, 2, 1]);
        // While typing too: the letters are typed, the arrows move.
        press(&ctx, &mut hub, Key::F);
        press(&ctx, &mut hub, Key::ArrowDown);
        assert_eq!(hub.prompt.selected, 2);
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
        // Over the second row.
        let at = first + vec2(200.0, 70.0);
        hub.pointer_entered();
        frame(&ctx, &mut hub, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut hub, Vec::new());
        assert_eq!(hub.prompt.selected, 0);
        frame(&ctx, &mut hub, vec![Event::PointerMoved(at + vec2(1.0, 0.0))]);
        assert_eq!(hub.prompt.selected, 1);
    }
}
