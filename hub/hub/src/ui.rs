//! The hub's interface, three columns of cards (`deskkit::hub`): the time and the machine (`deskkit::monitor`), the
//! applications as a list, and the processes (`deskkit::tasks`). The apps and the processes are searched and sorted each
//! in their own card; Shift + a motion key, or the pointer, moves the focus between the two. The keybinds take the
//! machine's place. The config may ask for the processes' column. Space puts the hub's own actions in the apps' place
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
    focus::{self, Regions},
    hub,
    input::Pressed,
    items,
    keys::Keymap,
    mini,
    monitor::{self, Set},
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    system::{self, History, Reading, Sampler, Status},
    tasks::{Act, Signal, Tasks},
    theme,
};
use egui::{Context, Event, Key, TextureHandle, TextureOptions, Ui};

use crate::{
    apps::{self, App},
    icons::{self, Lookup},
    memory::Shares,
    menu::{self, Pane, Panes},
    paper::{self, Paper},
    status::Watch,
    tools::{Header, Place},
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
            locked: Default::default(),
            rest: None,
            leaving: None,
        };
        hub.tick(true);
        hub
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

    /// Puts `pane` up, as picked from the menu.
    pub fn switch(&mut self, pane: Pane) {
        self.open(pane);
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
        self.panes.open_by(settings.opening);
    }

    /// Lets the pickers of networks and outputs run their programs: only on the hub that runs.
    pub fn go_live(&mut self, ctx: &Context) {
        // The mini hub borrows the hub's watcher of the clipboard when it shows it.
        self.panes.go_live(ctx, self.has_clipboard);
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
            other.open(Pane::Apps);
        }
        std::mem::swap(&mut self.panes.clp, &mut other.panes.clp);
        std::mem::swap(&mut self.has_clipboard, &mut other.has_clipboard);
        self.open(Pane::Clp);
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
        let mut columns = hub::columns(ui.max_rect(), self.processes);
        if self.panes.shown_tool().is_some_and(|tool| tool.fills()) {
            return self.show_filled(ui, ui.max_rect(), columns.scale);
        }
        // Not twice: in the apps' place they are not also beside it.
        if self.panes.shown == Pane::Top {
            columns.tasks = None;
        }
        if columns.tasks.is_some() || self.panes.shown == Pane::Top {
            self.shares.follow(&mut self.tasks, &self.reading.processes);
        }
        hub::separators(ui, &columns);
        // The list follows the UI zoom, the cards do not.
        let unit = columns.scale * ui.ctx().zoom_factor();
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(columns.apps));
        match columns.tasks {
            Some(rect) => regions.add(Region::Tasks, focus::area(rect)),
            None => self.focus_on(Region::Apps),
        }
        self.pointer(ui, &regions);
        if let Some(act) = self.keys_in(ui, &regions) {
            self.carry_out(act);
        }

        if self.help {
            let sorts = SORTS.map(|(_, letter, name, _)| (letter, name));
            let rect = columns.machine.unwrap_or(columns.apps);
            let processes = self.processes || self.panes.shown == Pane::Top;
            hub::keys(ui, rect, columns.scale, &self.keys, &sorts, processes);
        } else if let Some(rect) = columns.machine {
            let (time, date) = self.time.clone();
            let shown = monitor::Shown { reading: &self.reading, history: &self.history, status: &self.status };
            let time = monitor::Time { time: &time, date: &date };
            if let Some(set) = monitor::show(ui, rect, columns.scale, time, shown) {
                self.set(set);
                ui.ctx().request_repaint();
            }
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        if !(self.help && columns.machine.is_none()) {
            self.middle(ui, columns.apps, columns.scale, unit, pointed);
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

    /// A tool that takes all the room: nothing is beside it.
    fn show_filled(&mut self, ui: &mut Ui, rect: egui::Rect, scale: f32) {
        self.focus = Region::Apps;
        let mut regions = Regions::default();
        regions.add(Region::Apps, focus::area(rect));
        self.keys_in(ui, &regions);
        // The keys may have left it, or opened another.
        if self.panes.shown_tool().is_none_or(|tool| !tool.fills()) {
            return ui.ctx().request_repaint();
        }
        let pointed = focus::pointed(ui) && !std::mem::take(&mut self.arrived);
        let unit = scale * ui.ctx().zoom_factor();
        self.middle(ui, rect, scale, unit, pointed);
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
            return self.show_filled(ui, areas.card.shrink(8.0 * areas.scale), areas.scale);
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
                    let rate = |bytes| format!("{}/s", system::human(bytes / 1024));
                    said.push(("down".into(), rate(self.reading.net_down)));
                    said.push(("up".into(), rate(self.reading.net_up)));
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
        let unit = mini::list_unit(&areas, ui.ctx());
        self.middle(ui, body, areas.scale, unit, pointed);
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
    fn middle(&mut self, ui: &mut Ui, rect: egui::Rect, scale: f32, unit: f32, pointed: bool) {
        let focused = self.focus == Region::Apps;
        let help = self.help;
        match self.panes.shown {
            Pane::Apps => self.apps_card(ui, rect, scale, unit, pointed),
            Pane::Menu => {
                let menu = &mut self.panes.menu;
                if let Some(action) = menu.show(ui, rect, scale, unit, &self.keys, focused, pointed, help) {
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
                let act = tasks.show(ui, rect, scale, unit, &self.keys, &self.reading, focused, pointed, help);
                if let Some(act) = act {
                    self.carry_out(act);
                }
            }
            Pane::Net | Pane::Blu | Pane::Aud | Pane::Clp | Pane::Wrk | Pane::Pic | Pane::Mus => {
                let place = Place { rect, scale, unit, keys: &self.keys, focused, pointed, help };
                if let Some(tool) = self.panes.tool() {
                    tool.show(ui, place);
                }
                self.after_tool();
                if self.panes.tool().is_some_and(|tool| tool.left()) {
                    self.open(Pane::Apps);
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
            self.open(Pane::Apps);
            self.launch = Some(Start::Leave);
        }
    }

    /// An entry of the menu: a widget takes the apps' place; anything else is asked of the outside.
    fn pick_action(&mut self, action: Action) {
        match action {
            Action::Top => self.open(Pane::Top),
            Action::Net => self.open(Pane::Net),
            Action::Blu => self.open(Pane::Blu),
            Action::Aud => self.open(Pane::Aud),
            Action::Clp => self.open(Pane::Clp),
            Action::Wrk => self.open(Pane::Wrk),
            Action::Pic => self.open(Pane::Pic),
            Action::Mus => self.open(Pane::Mus),
            Action::Screen | Action::Lock | Action::Logout | Action::Reboot | Action::Shut => {
                self.launch = Some(Start::System(action))
            }
        }
    }

    /// Puts `pane` in the apps' place, fresh, and gives it the keys.
    fn open(&mut self, pane: Pane) {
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
                self.open(pane);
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
                self.open(Pane::Apps);
                continue;
            }
            if deskkit::input::plain(&event, hub::QUIT) && self.quits() {
                self.open(Pane::Apps);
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
    fn apps_card(&mut self, ui: &mut Ui, rect: egui::Rect, scale: f32, unit: f32, pointed: bool) {
        let mut chips: Vec<hub::Chip> =
            SORTS.iter().map(|&(sort, letter, _, label)| (letter, label, sort == self.sort)).collect();
        chips.push((INVERT, "Invert", self.reverse));
        let has_keys = self.focus == Region::Apps;
        let typed = has_keys && self.prompt.takes_text();
        let doing = hub::Doing::of(&self.prompt, has_keys, self.help);
        let hint = hub::search_hint(self.apps.len(), "application", "applications");
        let prompt = &mut self.prompt;
        let search = |ui: &mut Ui, room, font| {
            prompt.search_box(ui, "hub", room, font, &hint, has_keys);
        };
        let (room, picked) = hub::apps_card(ui, rect, scale, doing, typed, &chips, &self.keys, search);
        if let Some(letter) = picked {
            self.pick_sort(letter);
            ui.ctx().request_repaint();
        }
        let results = self.results();
        let command = apps::command(&self.prompt.query).map(str::to_string);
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
            let Row::App(at) = results[i] else {
                return hub::command_row(ui, unit, lit, command.as_deref().unwrap_or_default());
            };
            let app = &apps[at];
            let icon = icon(&ctx, lookup, textures, *icon_px, app);
            hub::app_row(ui, unit, lit, &app.name, &app.description, icon)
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
    prompt.open_search();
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
            let picture = icons::first(lookup, &[&app.icon, app.kind, icons::GENERIC], px)?;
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

    #[test]
    fn q_leaves_a_tool_that_has_nothing_open() {
        let ctx = Context::default();
        let mut hub = Hub::new(&ctx);
        let q = || stroke(Key::Q, Default::default(), "q");
        // The pictures start with no search: q leaves at once, and is not typed into the apps' search.
        hub.switch(Pane::Pic);
        frame(&ctx, &mut hub, q());
        assert_eq!((hub.pane(), hub.prompt.query.as_str()), (Pane::Apps, ""));
        // The windows start in their search: q types, until Esc has left the field.
        hub.switch(Pane::Wrk);
        // The field takes the keyboard as it is first drawn.
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, q());
        assert_eq!((hub.pane(), hub.panes.wrk.widget.prompt.query.as_str()), (Pane::Wrk, "q"));
        hub.switch(Pane::Apps);
        hub.switch(Pane::Wrk);
        press(&ctx, &mut hub, Key::Escape);
        frame(&ctx, &mut hub, q());
        assert_eq!(hub.pane(), Pane::Apps);
        // A sort being picked is not left by it.
        hub.switch(Pane::Top);
        press(&ctx, &mut hub, Key::Escape);
        frame(&ctx, &mut hub, stroke(Key::S, Default::default(), "s"));
        frame(&ctx, &mut hub, q());
        assert_eq!(hub.pane(), Pane::Top);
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
            kind: "",
            exec: "true".into(),
            terminal: false,
            added: 0,
        };
        hub.apps = (0..n).map(|i| app(char::from(b'a' + i).to_string())).collect();
        // Nothing of the user's is read or written.
        hub.usage = Usage::default();
        // With the processes beside, as the tests of the columns want.
        hub.processes = true;
        hub
    }

    fn launched(hub: &mut Hub) -> Option<String> {
        hub.take_launch().map(|start| match start {
            Start::App(app) => app.name,
            Start::Command(command) => format!("$ {command}"),
            Start::System(action) => format!("{action:?}"),
            Start::Leave => "leave".into(),
        })
    }

    #[test]
    fn a_typed_command_is_run() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        frame(&ctx, &mut hub, Vec::new());
        // The search has the keyboard from the second frame.
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, vec![Event::Text("sh -c true".into())]);
        assert_eq!(hub.prompt.query, "sh -c true");
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(launched(&mut hub), Some("$ sh -c true".into()));
        // An application whose name starts so stays first.
        hub.apps[0].name = "Shell".into();
        hub.prompt.query = "sh".into();
        assert_eq!(hub.results(), vec![Row::App(0), Row::Command]);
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
        assert_eq!(hub.listed(), vec![2, 1, 0]);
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
        assert_eq!(hub.sort, Sort::Often);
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

    /// Every text one frame of the hub draws.
    fn texts(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Vec<String> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| hub.show(ui));
        output.textures_delta.clear();
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        output.shapes.iter().filter_map(text).collect()
    }

    #[test]
    fn a_key_is_hinted_once_and_only_where_it_works() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        let hinted =
            |texts: &[String]| ["Find", "Sort", "? Help", "F", "S"].map(|h| texts.iter().filter(|t| *t == h).count());
        // While the search is typed, letters type.
        assert_eq!(hinted(&texts(&ctx, &mut hub, Vec::new())), [0, 0, 0, 0, 0]);
        texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
        assert_eq!(hinted(&texts(&ctx, &mut hub, Vec::new())), [1, 1, 1, 0, 0]);
        // The order being picked has its keys on the chips and none at the foot.
        texts(&ctx, &mut hub, stroke(Key::S, Default::default(), ""));
        let drawn = texts(&ctx, &mut hub, Vec::new());
        assert_eq!(hinted(&drawn), [0, 0, 0, 0, 0]);
        assert_eq!(drawn.iter().filter(|t| *t == "Invert").count(), 1);
    }

    #[test]
    fn a_key_hint_does_on_a_click_what_its_key_does() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        texts(&ctx, &mut hub, Vec::new());
        texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
        let click = |hub: &mut Hub, name: &str| {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
            let input = RawInput { screen_rect, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| hub.show(ui));
            output.textures_delta.clear();
            let at = output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == name => Some(t.pos + t.galley.size() / 2.0),
                _ => None,
            });
            let pos = at.unwrap_or_else(|| panic!("no hint {name}"));
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [vec![Event::PointerMoved(pos)], vec![button(true)], vec![button(false)], Vec::new()] {
                texts(&ctx, hub, events);
            }
        };
        click(&mut hub, "Sort");
        assert!(hub.prompt.mode == Mode::Sort);
        texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
        click(&mut hub, "Find");
        assert!(hub.prompt.takes_text());
        texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
        click(&mut hub, "? Help");
        assert!(hub.help);
    }

    #[test]
    fn without_the_processes_there_is_no_column_to_go_to() {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        // The processes' column is told by its search box.
        let searches = |t: &String| t.starts_with("Search") && t.contains("task");
        assert!(texts(&ctx, &mut hub, Vec::new()).iter().any(searches));
        hub.focus = Region::Tasks;
        hub.processes = false;
        assert!(!texts(&ctx, &mut hub, Vec::new()).iter().any(searches));
        assert_eq!(hub.focus, Region::Apps);
        shift(&ctx, &mut hub, Key::L);
        assert_eq!(hub.focus, Region::Apps);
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
        press(&ctx, &mut hub, Key::O);
        assert_eq!(hub.listed(), vec![2, 1, 0]);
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
        assert_eq!(hub.listed(), vec![1, 2, 0]);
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

    /// Let go again, or egui takes the next press for a repeat.
    fn space_bar(ctx: &Context, hub: &mut Hub) {
        frame(ctx, hub, stroke(Key::Space, Default::default(), " "));
        let (key, modifiers) = (Key::Space, Default::default());
        let up = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers };
        frame(ctx, hub, vec![up]);
    }

    fn typed(ctx: &Context, hub: &mut Hub, key: Key, text: &str) {
        frame(ctx, hub, stroke(key, Default::default(), text));
    }

    /// A shown hub with its search taking keys.
    fn shown() -> (Context, Hub) {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, Vec::new());
        (ctx, hub)
    }

    /// Lets the time pass in which the rest of a typed name may still come.
    fn wait(ctx: &Context, hub: &mut Hub) {
        for _ in 0..60 {
            frame(ctx, hub, Vec::new());
        }
    }

    /// Picks the action named, from the apps: by its name, and Enter for the ones that wait for it.
    fn run_action(ctx: &Context, hub: &mut Hub, name: &str) {
        space_bar(ctx, hub);
        frame(ctx, hub, vec![Event::Text(name.into())]);
        frame(ctx, hub, Vec::new());
        if matches!(name, "lock" | "logout" | "reboot" | "shut") {
            assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, name));
            press(ctx, hub, Key::Enter);
        }
        wait(ctx, hub);
    }

    #[test]
    fn a_tool_opens_by_its_name_and_the_rest_of_it_goes_nowhere() {
        let (ctx, mut hub) = shown();
        space_bar(&ctx, &mut hub);
        typed(&ctx, &mut hub, Key::T, "t");
        frame(&ctx, &mut hub, Vec::new());
        assert_eq!(hub.panes.shown, Pane::Top);
        typed(&ctx, &mut hub, Key::O, "o");
        typed(&ctx, &mut hub, Key::P, "p");
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!((hub.tasks.prompt.query.as_str(), hub.tasks.asking()), ("", None));
        // Anything else is the tool's.
        typed(&ctx, &mut hub, Key::Z, "z");
        assert_eq!(hub.tasks.prompt.query, "z");
    }

    #[test]
    fn a_screenshot_waits_until_its_name_is_typed_out() {
        let (ctx, mut hub) = shown();
        space_bar(&ctx, &mut hub);
        typed(&ctx, &mut hub, Key::S, "s");
        typed(&ctx, &mut hub, Key::C, "c");
        for (key, text) in [(Key::R, "r"), (Key::E, "e"), (Key::E, "e"), (Key::N, "n")] {
            typed(&ctx, &mut hub, key, text);
            assert!(hub.launch.is_none());
        }
        wait(&ctx, &mut hub);
        assert!(matches!(hub.take_launch(), Some(Start::System(Action::Screen))));
    }

    #[test]
    fn escape_in_a_tool_first_leaves_the_search_so_that_the_keys_move() {
        use deskkit::networks::{Event as Got, Network};
        let (ctx, mut hub) = shown();
        run_action(&ctx, &mut hub, "net");
        let net = |ssid: &str, active| Network { ssid: ssid.into(), signal: 50, secured: false, saved: true, active };
        hub.panes.net.widget.got(Got::Listed { networks: vec![net("a", false), net("b", false)], scanning: false });
        frame(&ctx, &mut hub, Vec::new());
        // Not connected: the search is open.
        assert!(hub.panes.net.widget.prompt.takes_text());
        press(&ctx, &mut hub, Key::Escape);
        assert_eq!(hub.panes.shown, Pane::Net);
        press(&ctx, &mut hub, Key::K);
        assert_eq!((hub.panes.net.widget.prompt.selected, hub.panes.net.widget.prompt.query.as_str()), (1, ""));
        press(&ctx, &mut hub, Key::Escape);
        assert_eq!(hub.panes.shown, Pane::Apps);
        // Connected: the keys are the list's at once.
        run_action(&ctx, &mut hub, "net");
        hub.panes.net.widget.got(Got::Listed { networks: vec![net("a", true), net("b", false)], scanning: false });
        frame(&ctx, &mut hub, Vec::new());
        assert!(!hub.panes.net.widget.prompt.takes_text());
    }

    #[test]
    fn space_asks_for_the_actions_only_with_nothing_searched_for() {
        let (ctx, mut hub) = shown();
        space_bar(&ctx, &mut hub);
        assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, ""));
        assert!(hub.panes.menu.prompt.takes_text());
        space_bar(&ctx, &mut hub);
        assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, ""));
        // Typed into, it types: a command keeps its spaces. Also when the letter came with it.
        frame(&ctx, &mut hub, vec![Event::Text("sh".into())]);
        space_bar(&ctx, &mut hub);
        assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, "sh "));
        hub.shown();
        frame(&ctx, &mut hub, Vec::new());
        frame(&ctx, &mut hub, Vec::new());
        let mut both = stroke(Key::A, Default::default(), "a");
        both.extend(stroke(Key::Space, Default::default(), " "));
        frame(&ctx, &mut hub, both);
        assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, "a "));
    }

    #[test]
    fn escape_leaves_the_actions_and_a_shown_hub_starts_on_the_apps() {
        let (ctx, mut hub) = shown();
        space_bar(&ctx, &mut hub);
        // Two start so: nothing opens yet.
        typed(&ctx, &mut hub, Key::S, "s");
        // What is typed goes first, then the menu.
        press(&ctx, &mut hub, Key::Escape);
        press(&ctx, &mut hub, Key::Escape);
        assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, ""));
        press(&ctx, &mut hub, Key::Escape);
        assert_eq!(hub.panes.shown, Pane::Apps);
        run_action(&ctx, &mut hub, "aud");
        assert_eq!(hub.panes.shown, Pane::Aud);
        hub.shown();
        assert_eq!(hub.panes.shown, Pane::Apps);
    }

    #[test]
    fn the_actions_that_leave_the_hub_are_asked_of_the_outside() {
        for (name, action) in [
            ("screen", Action::Screen),
            ("lock", Action::Lock),
            ("logout", Action::Logout),
            ("reboot", Action::Reboot),
            ("shut", Action::Shut),
        ] {
            let (ctx, mut hub) = shown();
            run_action(&ctx, &mut hub, name);
            // Not launched: only what `launch` would do is looked at.
            assert!(matches!(hub.take_launch(), Some(Start::System(a)) if a == action), "{name}");
            assert_eq!(hub.panes.shown, Pane::Apps);
        }
        // Enter on a fresh menu only shows the processes.
        let (ctx, mut hub) = shown();
        space_bar(&ctx, &mut hub);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(hub.panes.shown, Pane::Top);
        assert!(hub.take_launch().is_none());
    }

    #[test]
    fn top_puts_the_processes_in_the_apps_place_with_or_without_their_column() {
        for beside in [false, true] {
            let (ctx, mut hub) = shown();
            hub.processes = beside;
            run_action(&ctx, &mut hub, "top");
            assert_eq!((hub.panes.shown, hub.focus), (Pane::Top, Region::Apps));
            typed(&ctx, &mut hub, Key::Z, "z");
            assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", ""));
            // The column beside is not drawn as well.
            shift(&ctx, &mut hub, Key::L);
            assert_eq!(hub.focus, Region::Apps);
            for _ in 0..3 {
                press(&ctx, &mut hub, Key::Escape);
            }
            assert_eq!(hub.panes.shown, Pane::Apps);
        }
    }

    /// One frame of the mini hub; says every text it draws.
    fn card(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Vec<String> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, deskkit::mini::SIZE));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| hub.show(ui));
        output.textures_delta.clear();
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        output.shapes.iter().filter_map(text).collect()
    }

    /// A mini hub with apps `a`, `b`, `c`, drawn twice so that its search takes keys.
    fn mini_hub() -> (Context, Hub) {
        let (ctx, mut hub) = (Context::default(), hub_of(3));
        hub.mini = true;
        hub.processes = false;
        hub.read_at = Instant::now() + Duration::from_secs(600);
        card(&ctx, &mut hub, Vec::new());
        card(&ctx, &mut hub, Vec::new());
        (ctx, hub)
    }

    fn key(ctx: &Context, hub: &mut Hub, key: Key, text: &str) -> Vec<String> {
        let mut drawn = card(ctx, hub, stroke(key, Default::default(), text));
        let up =
            Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Default::default() };
        drawn.extend(card(ctx, hub, vec![up]));
        drawn
    }

    #[test]
    fn a_summoned_card_reads_after_it_is_drawn_and_processes_only_to_list_them() {
        let (_, mut hub) = mini_hub();
        hub.refresh();
        hub.apps.clear();
        hub.summoned(Pane::Apps);
        assert!(hub.apps.is_empty() && hub.due(), "nothing is read before the first frame");
        assert!(hub.refresh() && !hub.due() && !hub.refresh());
        assert!(hub.reading.processes.is_empty() && hub.reading.ram_total > 0);
        hub.switch(Pane::Top);
        assert!(hub.refresh());
        assert!(!hub.reading.processes.is_empty());
    }

    #[test]
    fn a_card_that_is_away_is_read_for_only_if_the_config_asks() {
        let (_, mut hub) = mini_hub();
        hub.read_at = Instant::now() - STATS_EVERY;
        hub.reading = Reading::default();
        hub.read_unseen();
        assert_eq!(hub.reading.ram_total, 0);
        hub.background = true;
        hub.locked.store(true, Ordering::Relaxed);
        hub.read_unseen();
        assert_eq!(hub.reading.ram_total, 0, "locked");
        hub.locked.store(false, Ordering::Relaxed);
        hub.read_unseen();
        assert!(hub.reading.ram_total > 0 && hub.reading.processes.is_empty() && !hub.sample_due());
    }

    #[test]
    fn the_mini_hub_is_one_card_with_the_machine_in_brief_over_the_apps() {
        let (ctx, mut hub) = mini_hub();
        let drawn = card(&ctx, &mut hub, Vec::new());
        for text in ["CPU", "MEMORY", "NETWORK", "Search 3 applications…", "a", "b"] {
            assert!(drawn.iter().any(|t| t == text), "{text}: {drawn:?}");
        }
        assert!(!drawn.iter().any(|t| t.contains("task") || t == "SYSTEM"));
        key(&ctx, &mut hub, Key::B, "b");
        assert_eq!(hub.prompt.query, "b");
        key(&ctx, &mut hub, Key::Enter, "");
        assert_eq!(launched(&mut hub), Some("b".into()));
    }

    #[test]
    fn escape_unwinds_the_mini_hub_and_then_puts_it_away() {
        let (ctx, mut hub) = mini_hub();
        // A fresh one: out of the search field, where the sort key works, then the card.
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(!hub.take_close() && !hub.prompt.takes_text());
        key(&ctx, &mut hub, Key::S, "s");
        key(&ctx, &mut hub, Key::N, "n");
        assert_eq!(hub.sort, Sort::New);
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(hub.take_close());
        hub.dismissed();
        card(&ctx, &mut hub, Vec::new());
        card(&ctx, &mut hub, Vec::new());
        key(&ctx, &mut hub, Key::B, "b");
        assert_eq!(hub.prompt.query, "b");
        // Out of the field, then the search, then the card.
        for _ in 0..2 {
            key(&ctx, &mut hub, Key::Escape, "");
            assert!(!hub.take_close());
        }
        assert_eq!(hub.prompt.query, "");
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(hub.take_close());
        // From a pane: back to the apps first.
        hub.switch(Pane::Aud);
        card(&ctx, &mut hub, Vec::new());
        card(&ctx, &mut hub, Vec::new());
        key(&ctx, &mut hub, Key::Escape, "");
        assert_eq!((hub.pane(), hub.take_close()), (Pane::Apps, false));
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(!hub.take_close());
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(hub.take_close());
    }

    #[test]
    fn the_mini_hub_has_the_actions_and_is_put_away_clean() {
        let (ctx, mut hub) = mini_hub();
        key(&ctx, &mut hub, Key::Space, " ");
        assert_eq!(hub.pane(), Pane::Menu);
        key(&ctx, &mut hub, Key::Enter, "");
        assert_eq!(hub.pane(), Pane::Top);
        key(&ctx, &mut hub, Key::Z, "z");
        hub.dismissed();
        assert_eq!((hub.pane(), hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), (Pane::Apps, "", ""));
    }

    #[test]
    fn the_clipboard_is_with_the_hub_that_shows_it() {
        let ((_, mut mini), (_, mut hub)) = (mini_hub(), shown());
        mini.has_clipboard = false;
        hub.open(Pane::Clp);
        assert!(!mini.borrow_clipboard(&mut hub), "the mini hub is not showing it");
        mini.switch(Pane::Clp);
        assert!(mini.borrow_clipboard(&mut hub));
        assert_eq!(
            (mini.has_clipboard, hub.has_clipboard, hub.pane(), mini.pane()),
            (true, false, Pane::Apps, Pane::Clp)
        );
        hub.open(Pane::Clp);
        assert!(hub.borrow_clipboard(&mut mini));
        assert_eq!((hub.has_clipboard, mini.pane()), (true, Pane::Apps));
    }

    #[test]
    fn a_network_is_asked_for_with_its_password_and_nothing_runs() {
        use deskkit::networks::{Act, Event as Got, Network};
        let (ctx, mut hub) = shown();
        run_action(&ctx, &mut hub, "net");
        assert_eq!(hub.panes.net.sent, [Act::Rescan]);
        let cafe = Network { ssid: "cafe".into(), signal: 50, secured: true, saved: false, active: false };
        hub.panes.net.widget.got(Got::Listed { networks: vec![cafe], scanning: false });
        frame(&ctx, &mut hub, Vec::new());
        press(&ctx, &mut hub, Key::Enter);
        let connect = |password| Act::Connect { ssid: "cafe".into(), password };
        assert_eq!(hub.panes.net.sent.last(), Some(&connect(None)));
        hub.panes.net.widget.got(Got::Password { ssid: "cafe".into(), rejected: false });
        frame(&ctx, &mut hub, Vec::new());
        // Space, capitals and `?` are all part of it.
        space_bar(&ctx, &mut hub);
        shift(&ctx, &mut hub, Key::L);
        typed(&ctx, &mut hub, Key::Questionmark, "?");
        assert_eq!((hub.panes.shown, hub.focus, hub.help), (Pane::Net, Region::Apps, false));
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(hub.panes.net.sent.last(), Some(&connect(Some(" L?".into()))));
        assert_eq!(hub.panes.net.widget.prompt.query, "");
    }

    #[test]
    fn an_output_is_made_the_default() {
        use deskkit::outputs::{Act, Event as Got, Output};
        let (ctx, mut hub) = shown();
        run_action(&ctx, &mut hub, "aud");
        let output = |name: &str, default| Output {
            name: name.into(),
            description: name.into(),
            default,
            input: false,
            level: None,
            muted: false,
        };
        hub.panes.aud.widget.got(Got::Listed(vec![output("speakers", true), output("headset", false)]));
        frame(&ctx, &mut hub, Vec::new());
        press(&ctx, &mut hub, Key::ArrowDown);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(hub.panes.aud.sent.last(), Some(&Act::Set("headset".into())));
    }
}
