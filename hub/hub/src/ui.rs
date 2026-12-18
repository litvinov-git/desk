//! The hub's interface, three columns of cards (`deskkit::hub`): the time and the machine (`deskkit::monitor`), the
//! applications as a list, and the processes (`deskkit::tasks`). The apps and the processes are searched and sorted each
//! in their own card; Shift + a motion key, or the pointer, moves the focus between the two. The keybinds take the
//! machine's place. The notification center (`deskkit::notification`) is a column of its own, on unless the config says
//! otherwise (`notifs`); the config may ask for the processes' column too. Space puts the hub's own actions in the apps' place
//! (`menu`), and what they show takes it too. Nothing here knows about Wayland: it is given egui input, says which app to launch and asks the
//! status thread for what a slider was moved to.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use deskkit::{
    actions::{self, Action},
    card::Chip,
    focus::{self, Regions},
    hub,
    hub::Place,
    input::Pressed,
    items,
    keys::Keymap,
    mini,
    monitor::{self, Set},
    notification::Center,
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    system::{self, History, Reading, Sampler, Status},
    tasks::{Act, Signal, Tasks},
    text, theme,
};
use egui::{Context, Event, Key, TextureHandle, Ui};

use crate::{
    apps::{self, App},
    icons::{self, Lookup},
    memory::Shares,
    menu::{self, Pane, Panes},
    notifs::{self, Source},
    paper::{self, Paper},
    status::Watch,
    tools::Header,
    usage::Usage,
};

/// How often the stats are read.
const STATS_EVERY: Duration = Duration::from_secs(2);
/// How soon the processes are read again after one was told to end.
const AFTER_ACT: Duration = Duration::from_millis(300);
/// How long after the last letter typed an action that leaves the hub is done, in seconds: what follows of its name
/// is not for the program it starts.
const BEFORE_LEAVING: f64 = 0.35;

/// A row of the apps' list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    /// The application at this index.
    App(usize),
    /// What is typed, run as a command.
    Command,
}

/// What was asked to be started.
pub enum Start {
    App(App),
    Command(String),
    /// One of the hub's own actions that leaves it: the screenshot, the lock, the power.
    System(Action),
    /// A tool did what the visit was for: nothing is started.
    Leave,
}

impl Start {
    pub fn launch(&self) {
        match self {
            Self::App(app) => app.launch(),
            Self::Command(command) => apps::run(command),
            Self::System(action) => menu::perform(*action),
            Self::Leave => {}
        }
    }
}

/// The columns that take the keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    /// The middle one: the apps, or what has their place.
    Apps,
    /// The notification center.
    Center,
    Tasks,
}

/// An order of the applications.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sort {
    Name,
    /// The newest installed first.
    New,
    /// The most launched from the hub first.
    Often,
}

/// The orders as (order, sort letter, name, what its chip says), in the order of the chips.
const SORTS: [(Sort, char, &str, &str); 3] =
    [(Sort::Name, 'a', "name", "A–Z"), (Sort::New, 'n', "new", "New"), (Sort::Often, 'o', "often", "Often")];

/// The touchpad's factor the config asks for.
fn touchpad(settings: paper::Settings) -> f32 {
    settings.touchpad.unwrap_or(paper::TOUCHPAD_DEFAULT) as f32 / 100.0
}

pub struct Hub {
    apps: Vec<App>,
    keys: Keymap,
    /// The search, the sort list and the highlighted result.
    prompt: Prompt,
    /// The order of the grid while nothing is searched for.
    sort: Sort,
    /// That order is inverted.
    reverse: bool,
    /// The processes' column, or in the apps' place (`top`).
    tasks: Tasks,
    /// Reads the processes' shares of the memory for their list, while it is shown.
    shares: Shares,
    /// What has the apps' place.
    panes: Panes,
    /// The config asks for that column.
    processes: bool,
    /// The notification center's column, and where its notifications come from.
    notifications: bool,
    center: Center,
    notifs: Box<dyn Source>,
    /// The column with the keys.
    focus: Region,
    /// How often each application has been launched.
    usage: Usage,
    /// The keybinds list is open.
    help: bool,
    launch: Option<Start>,
    /// The wallpaper, on the hub that runs.
    paper: Option<Paper>,
    /// The time and the date, as shown.
    time: (String, String),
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
    /// This is the mini hub (`deskkit::mini`): one card, no wallpaper, put away by Esc.
    mini: bool,
    /// The mini hub asks to be put away.
    close: bool,
    /// The network in use, for the mini hub's header.
    connection: mini::Connection,
    /// The applications and the network are to be read once what there is has been drawn (`refresh`).
    due_listing: bool,
    /// So is the machine.
    due_reading: bool,
    /// The card's figures are read also while it is away.
    background: bool,
    /// How far a touchpad scrolls, as a factor of Wayland's deltas (`touchpad_speed`).
    pub touchpad: f32,
    /// The session is locked: nothing is read for a card nobody can see.
    locked: Arc<AtomicBool>,
    /// This hub's clipboard tool is the one that watches.
    has_clipboard: bool,
    /// What is still being typed of the name of the tool that was opened by it.
    rest: Option<actions::Rest>,
    /// An action that leaves the hub, typed but not done yet.
    leaving: Option<(Action, actions::Rest)>,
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
            sort: Sort::Often,
            reverse: false,
            tasks: Tasks::default(),
            shares: Shares::default(),
            panes: Panes::default(),
            processes: false,
            notifications: false,
            center: Center::default(),
            notifs: Box::new(notifs::Offline::default()),
            focus: Region::Apps,
            usage: Usage::load(),
            help: false,
            launch: None,
            paper: None,
            time: clock(),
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
            mini: false,
            close: false,
            connection: Default::default(),
            has_clipboard: true,
            due_listing: false,
            due_reading: false,
            background: false,
            touchpad: paper::TOUCHPAD_DEFAULT as f32 / 100.0,
            locked: Default::default(),
            rest: None,
            leaving: None,
        };
        hub.tick(true);
        hub
    }

    /// The notification center's source, in place of the one that says there is no service.
    pub fn use_notifications(&mut self, source: Box<dyn Source>) {
        self.notifs = source;
        self.center = Center::default();
    }

    /// The mini hub, with its own state: what is typed or shown in the hub and in it do not disturb each other.
    pub fn mini(ctx: &Context) -> Self {
        Self { mini: true, has_clipboard: false, ..Self::new(ctx) }
    }

    /// The mini hub is brought up: fresh, on `pane`. It is drawn with what there already is, so that it is on screen at
    /// once; what has to be read is read after that (`refresh`).
    pub fn summoned(&mut self, pane: Pane) {
        self.usage = Usage::load();
        // It follows no config while away: what it says is read as the card comes up.
        match paper::settings() {
            Ok(settings) => {
                self.panes.open_by(settings.opening);
                self.background = settings.background;
                self.touchpad = touchpad(settings);
            }
            Err(err) => eprintln!("hub: {err}"),
        }
        self.rest = None;
        self.restart();
        self.switch(pane);
        self.time = clock();
        self.due_listing = true;
        // Kept read, the figures are current; the processes never are.
        // Not kept while the screen was locked, say.
        let old = self.read_at.elapsed() > 2 * STATS_EVERY;
        self.due_reading = !self.background || old || self.lists_processes();
    }

    /// Whether there is something to read after the frame just drawn.
    pub fn due(&self) -> bool {
        self.due_listing || self.due_reading
    }

    /// Reads what `summoned` or a change of pane left for after the first frame. Says whether it did, and so whether
    /// there is something else to draw.
    pub fn refresh(&mut self) -> bool {
        let due = self.due();
        if std::mem::take(&mut self.due_listing) {
            self.apps = apps::load();
            self.connection = crate::mini::connection();
        }
        if std::mem::take(&mut self.due_reading) {
            self.reading = self.sampler.read_with(self.lists_processes());
            // The load since the last reading says little: it is read again shortly.
            self.read_at = Instant::now() - STATS_EVERY + AFTER_ACT;
        }
        due
    }

    fn lists_processes(&self) -> bool {
        self.panes.shown == Pane::Top || !self.mini && self.processes
    }

    /// Reads the machine for a card that is away, if the config asks for that.
    pub fn read_unseen(&mut self) {
        if self.background && !self.locked.load(Ordering::Relaxed) && self.sample_due() {
            self.read_at = Instant::now();
            self.reading = self.sampler.read_with(false);
            self.connection = crate::mini::connection();
        }
    }

    /// The mini hub is put away: the tool shown is closed and what was typed is gone.
    pub fn dismissed(&mut self) {
        self.close = false;
        self.launch = None;
        self.restart();
    }

    pub fn pane(&self) -> Pane {
        self.panes.shown
    }

    /// Whether the mini hub asked to be put away, once.
    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.close)
    }

    /// Shows the config's wallpaper and the columns it asks for, and follows it.
    pub fn watch_wallpaper(&mut self, ctx: &Context) {
        self.paper = Some(Paper::new(ctx));
    }

    /// Takes over what the config says now.
    fn follow_settings(&mut self) {
        let Some(settings) = self.paper.as_ref().map(Paper::settings) else { return };
        if settings.processes && !self.processes {
            // The column is new: its list is not waited for until the next reading.
            self.due_reading = true;
        }
        self.processes = settings.processes;
        if settings.notifications != self.notifications {
            self.notifications = settings.notifications;
            self.notifs.wanted(self.notifications);
        }
        self.touchpad = touchpad(settings);
        self.panes.open_by(settings.opening);
    }

    /// Lets the pickers of networks and outputs run their programs: only on the hub that runs.
    pub fn go_live(&mut self, ctx: &Context) {
        // The mini hub borrows the hub's watcher of the clipboard when it shows it.
        self.panes.go_live(ctx, self.has_clipboard);
        if !self.mini {
            self.notifs.go_live(ctx);
        }
        if self.mini {
            // For the figures of a card that was never brought up.
            self.background = paper::settings().is_ok_and(|s| s.background);
            self.locked = crate::mini::watch_lock();
            self.connection = crate::mini::connection();
        }
        self.shares.go_live(ctx);
    }

    /// The clipboard's tool watches the clipboard all the time, so there is one in the process: a hub showing it takes
    /// it from `other`, which leaves it if it was shown there too. Says whether it changed hands.
    pub fn borrow_clipboard(&mut self, other: &mut Hub) -> bool {
        if self.panes.shown != Pane::Clp || self.has_clipboard || !other.has_clipboard {
            return false;
        }
        if other.panes.shown == Pane::Clp {
            other.switch(Pane::Apps);
        }
        std::mem::swap(&mut self.panes.clp, &mut other.panes.clp);
        std::mem::swap(&mut self.has_clipboard, &mut other.has_clipboard);
        self.switch(Pane::Clp);
        true
    }

    /// The hub got the keyboard (it was shown): a fresh search, the first application highlighted. The applications are listed again.
    pub fn shown(&mut self) {
        self.rest = None;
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
        let mut changed = self.paper.as_mut().is_some_and(Paper::changed);
        let time = clock();
        if time != self.time {
            self.time = time;
            changed = true;
        }
        if visible && self.read_at.elapsed() >= STATS_EVERY {
            self.read_at = Instant::now();
            self.reading = self.sampler.read_with(self.lists_processes());
            self.history.push(&self.reading);
            if self.mini {
                self.connection = crate::mini::connection();
            } else {
                self.watch.ask();
            }
            if let Some(paper) = &self.paper {
                paper.ask();
            }
            // The graphs move on with every reading.
            if let Some(tool) = self.panes.tool() {
                tool.sample();
            }
            changed = true;
        }
        changed
    }

    /// What was asked to be started, once.
    pub fn take_launch(&mut self) -> Option<Start> {
        let start = self.launch.take()?;
        if let Start::App(app) = &start {
            self.usage.launched(&app.id);
        }
        self.restart();
        Some(start)
    }

    /// Back to an empty search at the top of the apps, which have the keys. The orders stay.
    fn restart(&mut self) {
        self.prompt = fresh();
        self.tasks.reset();
        self.panes.open(Pane::Apps);
        self.focus = Region::Apps;
        self.help = false;
        self.leaving = None;
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.mini {
            return self.show_card(ui);
        }
        if let Some(status) = self.watch.take() {
            self.status = status;
        }
        let screen = ui.max_rect().size() * ui.ctx().pixels_per_point();
        let picture =
            self.paper.as_mut().and_then(|p| p.picture(ui.ctx(), [screen.x, screen.y].map(|v| v.round() as u32)));
        hub::look(ui, picture.as_ref());
        self.follow_settings();
        self.panes.update();
        self.leave_when_quiet(ui);
        if self.notifications
            && let Some(event) = self.notifs.poll()
        {
            self.center.got(event);
        }
        let mut columns = hub::columns_with(ui.max_rect(), self.processes, self.notifications);
        if self.panes.shown_tool().is_some_and(|tool| tool.fills()) {
            return self.show_filled(ui, ui.max_rect());
        }
        // Not twice: in the apps' place they are not also beside it.
        if self.panes.shown == Pane::Top {
            columns.tasks = None;
        }
        if columns.tasks.is_some() || self.panes.shown == Pane::Top {
            self.shares.follow(&mut self.tasks, &self.reading.processes);
        }
        hub::separators(ui, &columns);
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(columns.apps));
        for (region, rect) in [(Region::Center, columns.notifications), (Region::Tasks, columns.tasks)] {
            match rect {
                Some(rect) => regions.add(region, focus::area(rect)),
                None if self.focus == region => self.focus_on(Region::Apps),
                None => {}
            }
        }
        self.pointer(ui, &regions);
        if let Some(act) = self.keys_in(ui, &regions) {
            self.carry_out(act);
        }

        if self.help {
            let sorts = SORTS.map(|(_, letter, name, _)| (letter, name));
            let rect = columns.machine.unwrap_or(columns.apps);
            let processes = self.processes || self.panes.shown == Pane::Top;
            let extra = hub::Extra { processes, notifications: self.notifications };
            hub::keys(ui, rect, &self.keys, &sorts, extra);
        } else if let Some(rect) = columns.machine {
            let (time, date) = self.time.clone();
            let shown = monitor::Shown { reading: &self.reading, history: &self.history, status: &self.status };
            let time = monitor::Time { time: &time, date: &date };
            if let Some(set) = monitor::show(ui, rect, time, shown) {
                self.set(set);
                ui.ctx().request_repaint();
            }
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        if !(self.help && columns.machine.is_none()) {
            self.middle(ui, columns.apps, pointed);
        }
        if let Some(rect) = columns.notifications {
            let focused = self.focus == Region::Center;
            let place = Place { rect, keys: &self.keys, focused, pointed, help: self.help };
            if let Some(act) = self.center.show(ui, place) {
                self.notifs.ask(act);
            }
        }
        if let Some(rect) = columns.tasks {
            let focused = self.focus == Region::Tasks;
            let help = self.help;
            let place = Place { rect, keys: &self.keys, focused, pointed, help };
            let act = self.tasks.show(ui, place, &self.reading);
            if let Some(act) = act {
                self.carry_out(act);
            }
        }
    }

    /// A tool that takes all the room: nothing is beside it.
    fn show_filled(&mut self, ui: &mut Ui, rect: egui::Rect) {
        self.focus = Region::Apps;
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(rect));
        self.keys_in(ui, &regions);
        // The keys may have left it, or opened another.
        if self.panes.shown_tool().is_none_or(|tool| !tool.fills()) {
            return ui.ctx().request_repaint();
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        self.middle(ui, rect, pointed);
    }

    /// The mini hub: the header, and under it what has the apps' place.
    fn show_card(&mut self, ui: &mut Ui) {
        self.follow_settings();
        self.panes.update();
        self.leave_when_quiet(ui);
        self.focus = Region::Apps;
        if self.panes.shown == Pane::Top {
            self.shares.follow(&mut self.tasks, &self.reading.processes);
        }
        let areas = mini::areas(ui.max_rect());
        mini::frame(ui, &areas);
        if self.panes.shown_tool().is_some_and(|tool| tool.fills()) {
            // Inside the card's round corners and border.
            return self.show_filled(ui, areas.card.shrink(8.0));
        }
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(areas.card));
        if let Some(act) = self.keys_in(ui, &regions) {
            self.carry_out(act);
        }
        if self.help {
            let sorts = SORTS.map(|(_, letter, name, _)| (letter, name));
            mini::keys(ui, &areas, &self.keys, &sorts, self.panes.shown == Pane::Top);
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        if self.help {
            return;
        }
        // What the tool says about its subject, else the machine in brief.
        let header = match self.panes.shown_tool() {
            Some(tool) => tool.header(),
            None => Header::Brief,
        };
        // A tool without a header has the whole card.
        let body = if matches!(header, Header::Bare) { areas.card } else { areas.body };
        let (time, date) = self.time.clone();
        match header {
            Header::Bare => {}
            _ if self.panes.shown == Pane::Top => mini::cores(ui, &areas, &time, &date, &self.reading),
            Header::Brief => {
                let brief =
                    mini::Brief { time: &time, date: &date, reading: &self.reading, connection: &self.connection };
                mini::brief(ui, &areas, brief);
            }
            Header::Info(mut said) => {
                if self.panes.shown == Pane::Net {
                    said.push(("down".into(), text::rate(self.reading.net_down)));
                    said.push(("up".into(), text::rate(self.reading.net_up)));
                }
                mini::info(ui, &areas, &time, &date, &said);
            }
            Header::Sound(output, input) => {
                let turned = mini::sound(ui, &areas, &time, &date, output.as_ref(), input.as_ref());
                if let Some((input, change)) = turned {
                    self.panes.aud.turn(input, change);
                    ui.ctx().request_repaint();
                }
            }
        }
        self.middle(ui, body, pointed);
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

    /// The middle column: the apps, or what has their place.
    fn middle(&mut self, ui: &mut Ui, rect: egui::Rect, pointed: bool) {
        let focused = self.focus == Region::Apps;
        let help = self.help;
        match self.panes.shown {
            Pane::Apps => self.apps_card(ui, rect, pointed),
            Pane::Menu => {
                let menu = &mut self.panes.menu;
                if let Some(action) = menu.show(ui, Place { rect, keys: &self.keys, focused, pointed, help }) {
                    match menu.take_rest() {
                        // Not while its name is still being typed: the rest would be for what it starts.
                        Some(rest) if action == Action::Screen => {
                            self.leaving = Some((action, rest));
                        }
                        rest => {
                            self.rest = rest;
                            self.pick_action(action);
                        }
                    }
                    ui.ctx().request_repaint();
                }
            }
            Pane::Top => {
                let tasks = &mut self.tasks;
                let place = Place { rect, keys: &self.keys, focused, pointed, help };
                let act = tasks.show(ui, place, &self.reading);
                if let Some(act) = act {
                    self.carry_out(act);
                }
            }
            // A tool: the panes left are the tools'.
            _ => {
                let place = Place { rect, keys: &self.keys, focused, pointed, help };
                if let Some(tool) = self.panes.tool() {
                    tool.show(ui, place);
                }
                self.after_tool();
                if self.panes.tool().is_some_and(|tool| tool.left()) {
                    self.switch(Pane::Apps);
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    /// Does the action typed for, once nothing more of its name is coming.
    fn leave_when_quiet(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        let Some((action, rest)) = &self.leaving else { return };
        if rest.quiet(now, BEFORE_LEAVING) {
            self.launch = Some(Start::System(*action));
            self.leaving = None;
        } else {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(BEFORE_LEAVING));
        }
    }

    /// Leaves the tool shown if it has done what the visit was for.
    fn after_tool(&mut self) {
        if self.panes.tool().is_some_and(|tool| tool.done()) {
            self.switch(Pane::Apps);
            self.launch = Some(Start::Leave);
        }
    }

    /// An entry of the menu: a widget takes the apps' place; anything else is asked of the outside.
    fn pick_action(&mut self, action: Action) {
        match Pane::of(action) {
            Some(pane) => self.switch(pane),
            None => self.launch = Some(Start::System(action)),
        }
    }

    /// Puts `pane` in the apps' place, fresh, and gives it the keys.
    pub fn switch(&mut self, pane: Pane) {
        if pane == Pane::Apps {
            self.prompt = fresh();
        }
        if pane == Pane::Top && self.panes.shown != Pane::Top {
            self.due_reading = true;
        }
        if pane == Pane::Top || self.panes.shown == Pane::Top {
            self.tasks.reset();
        }
        self.tasks.leave();
        self.panes.open(pane);
        self.focus = Region::Apps;
    }

    /// The prompt of the list that has the keys.
    fn focused_prompt(&self) -> &Prompt {
        match (self.focus, self.panes.shown) {
            (Region::Center, _) => &self.center.prompt,
            (Region::Tasks, _) | (Region::Apps, Pane::Top) => &self.tasks.prompt,
            (Region::Apps, Pane::Apps) => &self.prompt,
            (Region::Apps, Pane::Menu) => &self.panes.menu.prompt,
            // Only a tool is left.
            (Region::Apps, _) => self.panes.shown_tool().map_or(&self.prompt, |tool| tool.prompt()),
        }
    }

    /// Something is being typed that every key is part of.
    fn captured(&self) -> bool {
        self.focus == Region::Apps && self.panes.shown_tool().is_some_and(|tool| tool.captures())
    }

    /// The applications with nothing searched for and no order being picked.
    fn at_root(&self) -> bool {
        self.panes.shown == Pane::Apps && !self.prompt.searching() && self.prompt.mode != Mode::Sort
    }

    /// Whether Esc now leaves what has the apps' place: nothing searched for, and nothing open over its list.
    fn leaves_pane(&self) -> bool {
        let at_rest = match self.panes.shown {
            Pane::Apps => return false,
            Pane::Top => self.tasks.asking().is_none(),
            _ => self.panes.shown_tool().is_none_or(|tool| tool.at_rest()),
        };
        let prompt = self.focused_prompt();
        // A tool's first Esc only leaves the search being typed, so that the motion keys move in it.
        let typing = self.panes.shown != Pane::Menu && prompt.takes_text();
        self.focus == Region::Apps && at_rest && !prompt.searching() && !typing && prompt.mode != Mode::Sort
    }

    /// Whether the quit key now leaves the tool shown: it has the keys, with nothing open, typed or being sorted.
    fn quits(&self) -> bool {
        self.panes.shown != Pane::Menu && self.leaves_pane()
    }

    /// A click takes the focus to its column; a moving pointer does while no search is being typed.
    fn pointer(&mut self, ui: &Ui, regions: &Regions<Region>) {
        let clicked = ui.input(|i| i.pointer.any_pressed());
        let typing = self.focused_prompt().takes_text() || self.captured();
        let moved = focus::pointed(ui) && !self.arrived && !typing;
        if let Some(region) = focus::under_pointer(ui, clicked || moved, regions) {
            self.focus_on(region);
        }
    }

    fn focus_on(&mut self, region: Region) {
        if region != self.focus {
            self.focus = region;
            self.tasks.leave();
            self.center.leave();
            if let Some(tool) = self.panes.tool() {
                tool.leave();
            }
        }
    }

    /// The keys of the frame, each to the column that has the focus when it comes. Returns what was asked to be done to
    /// a process. Space, with nothing searched for in that column, asks for the hub's actions, or puts them away.
    fn keys_in(&mut self, ui: &mut Ui, regions: &Regions<Region>) -> Option<Act> {
        let mut act = None;
        // A key that moved the focus or asked for the actions: what it types goes nowhere.
        let mut used = false;
        // Text came this frame, which the search has not taken in yet.
        let mut typed = false;
        let now = ui.input(|i| i.time);
        // The events that were the rest of a tool's name, by their place.
        let mut eaten = Vec::new();
        // A clicked key hint comes as the press of its key, after the keys.
        let mut events = ui.input(|i| i.events.clone());
        events.extend(hub::clicked(ui.ctx()));
        for (at, event) in events.into_iter().enumerate() {
            let rest = self.leaving.as_mut().map(|l| &mut l.1).or(self.rest.as_mut());
            if rest.is_some_and(|rest| rest.eats(&event, now)) {
                eaten.push(at);
                continue;
            }
            if self.help {
                self.help = !routing::closes_help(&self.keys, &event);
                continue;
            }
            if self.captured() {
                if let Some(tool) = self.panes.tool() {
                    tool.event(&event, &self.keys);
                }
                self.after_tool();
                continue;
            }
            if space(&event) && !typed && self.focused_prompt().query.is_empty() {
                let pane = if self.panes.shown == Pane::Menu { Pane::Apps } else { Pane::Menu };
                self.switch(pane);
                used = true;
                continue;
            }
            typed |= matches!(event, Event::Text(_)) && !used && self.focused_prompt().takes_text();
            // Also while a search is typed: it has no use for capitals, and the columns are a key away.
            let way = self.keys.focus().into_iter().find(|(_, bind)| bind.pressed(&event));
            if let Some((way, _)) = way
                && self.focus == Region::Apps
                && self.panes.tool().is_some_and(|tool| tool.panel(way))
            {
                used = true;
                continue;
            }
            if let Some(region) = focus::moved(&event, &self.keys, self.focus, regions) {
                self.focus_on(region);
                used = true;
                continue;
            }
            if deskkit::input::plain(&event, Key::Escape) && self.leaves_pane() {
                self.switch(Pane::Apps);
                continue;
            }
            if deskkit::input::plain(&event, hub::QUIT) && self.quits() {
                self.switch(Pane::Apps);
                // The letter is not typed into the search of the applications.
                used = true;
                continue;
            }
            // The last step of the mini hub's Esc puts it away. Before it the search field is left, for the keys that move
            // and sort.
            let escape = deskkit::input::plain(&event, Key::Escape);
            if self.mini && escape && self.at_root() && !self.prompt.takes_text() {
                self.close = true;
                continue;
            }
            match (self.focus, self.panes.shown) {
                (Region::Apps, Pane::Apps) => match routing::list_event(&self.keys, &event, &mut self.prompt) {
                    Listed::Sort(letter) => self.pick_sort(letter),
                    Listed::Help => self.help = true,
                    Listed::Done | Listed::Options => {}
                },
                (Region::Center, _) => {
                    let (asked, help) = self.center.event(&event, &self.keys);
                    if let Some(act) = asked {
                        self.notifs.ask(act);
                    }
                    self.help |= help;
                }
                (Region::Tasks, _) | (Region::Apps, Pane::Top) => {
                    let (asked, help) = self.tasks.event(&event, &self.keys);
                    act = asked.or(act);
                    self.help |= help;
                }
                (Region::Apps, Pane::Menu) => self.help |= self.panes.menu.event(&event, &self.keys),
                (Region::Apps, _) => {
                    if let Some(tool) = self.panes.tool() {
                        self.help |= tool.event(&event, &self.keys);
                    }
                    self.after_tool();
                }
            }
        }
        let mut at = 0;
        ui.input_mut(|i| {
            i.events.retain(|_| {
                at += 1;
                !eaten.contains(&(at - 1))
            });
        });
        // A tool that reads the keys itself has them as they came.
        if !(self.captured() && self.panes.shown_tool().is_some_and(|tool| tool.fills())) {
            routing::take_used(ui, self.help);
        }
        if used {
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
        }
        act
    }

    /// The search box, the sort chips, and under them the applications as rows.
    fn apps_card(&mut self, ui: &mut Ui, rect: egui::Rect, pointed: bool) {
        let mut chips: Vec<_> =
            SORTS.iter().map(|&(sort, letter, _, label)| Chip::new(letter, label).on(sort == self.sort)).collect();
        chips.push(Chip::new(INVERT, "Invert").on(self.reverse));
        let has_keys = self.focus == Region::Apps;
        let doing = hub::Doing::of(&self.prompt, has_keys, self.help);
        let hint = hub::search_hint(self.apps.len(), "application", "applications");
        let search = ("hub", hint.as_str());
        let (room, picked) = hub::apps_card(ui, rect, doing, &chips, &self.keys, &mut self.prompt, search, has_keys);
        if let Some(letter) = picked {
            self.pick_sort(letter);
            ui.ctx().request_repaint();
        }
        let results = self.results();
        let command = apps::command(&self.prompt.query).map(str::to_string);
        let size = hub::ROW / theme::metrics(ui.ctx()).row;
        let ctx = ui.ctx().clone();
        // Pixels of the largest icon drawn: sharper ones are rendered when it grows.
        let px = (hub::ICON * ctx.pixels_per_point()).ceil() as u32;
        if px > self.icon_px {
            self.icon_px = px;
            self.textures.clear();
        }
        let mut list = hub::list_ui(ui, room, "apps");
        let Self { apps, prompt, lookup, textures, icon_px, .. } = self;
        // Esc drops the highlight.
        let lit = has_keys && prompt.item;
        let picked = items::list(&mut list, prompt, lit, pointed, results.len(), size, |ui, i, lit| {
            let Row::App(at) = results[i] else {
                return hub::command_row(ui, lit, command.as_deref().unwrap_or_default());
            };
            let app = &apps[at];
            let icon = icon(&ctx, lookup, textures, *icon_px, app);
            hub::app_row(ui, lit, &app.name, &app.description, icon)
        });
        if let Some(&row) = picked.and_then(|i| results.get(i)) {
            // Taken now: closing the search, just below, empties what was typed.
            self.launch = match row {
                Row::App(at) => self.apps.get(at).cloned().map(Start::App),
                Row::Command => command.map(Start::Command),
            };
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

    /// The rows listed: the applications, and what is typed if it can be run. The command comes first unless some
    /// application's name starts as it does.
    fn results(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self.listed().into_iter().map(Row::App).collect();
        if let Some(command) = apps::command(&self.prompt.query) {
            let start = command.to_lowercase();
            let named = self.apps.iter().any(|a| a.name.to_lowercase().starts_with(&start));
            rows.insert(if named { rows.len() } else { 0 }, Row::Command);
        }
        rows
    }

    /// The applications listed: the search's matches, best first, or all of them in the chosen order.
    fn listed(&self) -> Vec<usize> {
        let mut results = apps::search(&self.apps, &self.prompt.query);
        if !self.prompt.searching() {
            match self.sort {
                Sort::Name => {}
                Sort::New => results.sort_by_key(|&i| std::cmp::Reverse(self.apps[i].added)),
                Sort::Often => results.sort_by_key(|&i| std::cmp::Reverse(self.usage.count(&self.apps[i].id))),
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

/// A press of Space alone, not one held down.
fn space(event: &Event) -> bool {
    deskkit::input::plain(event, Key::Space) && !matches!(event, Event::Key { repeat: true, .. })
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

/// The time and the date now: "14:07", "Sat, 12 December".
fn clock() -> (String, String) {
    (base::local_time(c"%H:%M"), base::local_time(c"%a, %-d %B"))
}

/// The prompt of a shown hub: the search is open and being typed (a launcher is typed into first; the one difference from
/// the player's albums), the first application highlighted, at the top of the list.
fn fresh() -> Prompt {
    let mut prompt = Prompt::lit();
    prompt.type_at_once();
    prompt.top = true;
    prompt
}

/// The texture of the app's icon, else of its kind's, else the generic one, loaded once. Without any, the row has the
/// name's first letter.
fn icon<'a>(
    ctx: &Context,
    lookup: &Lookup,
    textures: &'a mut HashMap<String, Option<TextureHandle>>,
    px: u32,
    app: &App,
) -> Option<&'a TextureHandle> {
    textures
        .entry(format!("{}\n{}", app.icon, app.kind))
        .or_insert_with(|| {
            let names = [&app.icon, app.kind, icons::GENERIC];
            icons::texture(ctx, lookup, &names, px, &format!("icon-{}", app.icon))
        })
        .as_ref()
}

#[cfg(test)]
mod tests;
