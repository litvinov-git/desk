//! The machine's processes, in the hub's third column: how many there are and how long it is up, the busiest first or the
//! largest, searched and sorted as any list, and one of them ended. Enter or a click on a process (or the options key)
//! opens what can be done to it in the head; a letter does it, so no single key ends anything. Ported from
//! `deskkit/mockup/free/filled.html`.
//!
//! The highlight belongs to a process, not to a place: when the list is sorted again by a new reading it goes with it.
//! This module asks ([`Act`]); the app sends the signal.

use crate::{
    card::{self, Chip, Letter, Say},
    glyph::Glyph,
    hub::{self, Doing, Hint, Place},
    keys::Keymap,
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    search::fuzzy,
    system::{Process, ProcessOrder, Reading, Split},
    text, widgets,
};
use egui::{Align, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use fastframe_fonts::Weight;

/// The sort letters of the processes' orders, and their names.
pub const SORTS: [(ProcessOrder, char, &str); 2] =
    [(ProcessOrder::Cpu, 'c', "cpu"), (ProcessOrder::Memory, 'm', "memory")];
/// The sort letter that lists the shared libraries apart from the processes, and back. While the order is asked for the
/// letters do not move, so `l` is free for it.
pub const LIBRARIES: char = 'l';
/// The letters of what can be done to a process. Neither is a key that moves or searches.
pub const ACTIONS: [(Signal, char, &str); 2] = [(Signal::Terminate, 't', "terminate"), (Signal::Kill, 'x', "kill")];

/// A row's height, the widths of its columns, and where the line of their names is from the card's top.
const ROW: f32 = 36.0;
const CPU_WIDTH: f32 = 72.0;
const MEMORY_WIDTH: f32 = 76.0;
const HEAD: f32 = 89.0;

/// How a process is asked to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `SIGTERM`: to close.
    Terminate,
    /// `SIGKILL`: ended at once.
    Kill,
}

/// The process an action is about, as it was when asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub pid: u32,
    pub started: u64,
    pub name: String,
}

/// What is to be done, and to which process.
#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub target: Target,
    pub signal: Signal,
}

/// A row of the list: a position in the processes, or in the libraries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Process(usize),
    Library(usize),
}

/// What the highlight was put on.
#[derive(PartialEq)]
enum Chosen {
    Process(u32),
    Library(String),
}

/// The processes' list and its state.
pub struct Tasks {
    pub prompt: Prompt,
    pub order: ProcessOrder,
    /// That order is inverted.
    pub reverse: bool,
    /// The shared libraries are listed apart, and no process's memory has them.
    pub split: bool,
    /// The processes' shares of the memory, once the app has read them. Until then their resident memory is shown.
    shared: Option<Split>,
    /// What the highlight was put on; without it it stays on the first row.
    chosen: Option<Chosen>,
    /// The actions of this process are open.
    asking: Option<Target>,
    /// The actions of the highlighted process were asked for.
    wanted: bool,
    /// What went wrong with the last action.
    error: Option<String>,
}

impl Default for Tasks {
    /// The search is open, and typed into as soon as the column has the focus; the highlight on the first process.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.type_at_once();
        Self {
            prompt,
            order: ProcessOrder::default(),
            reverse: false,
            split: false,
            shared: None,
            chosen: None,
            asking: None,
            wanted: false,
            error: None,
        }
    }
}

impl Tasks {
    /// An empty search, the highlight at the top. The order stays, and the libraries stay apart.
    pub fn reset(&mut self) {
        let Self { order, reverse, split, shared, .. } = std::mem::take(self);
        *self = Self { order, reverse, split, shared, ..Self::default() };
        self.prompt.top = true;
    }

    /// Takes in the processes' shares of the memory, which the app reads while the list is shown (`system::split`, with
    /// the libraries apart if `split` is set).
    pub fn got(&mut self, shares: Split) {
        // One asked for before `split` changed is not of this list.
        if shares.apart == self.split {
            self.shared = Some(shares);
        }
    }

    /// Whether `got` has brought the figures of the list as it is now.
    pub fn has_shares(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| s.apart == self.split)
    }

    /// The process whose actions are open.
    pub fn asking(&self) -> Option<&Target> {
        self.asking.as_ref()
    }

    /// Opens the actions of a process.
    pub fn ask(&mut self, p: &Process) {
        // The letters of the actions are not typed into the search.
        self.prompt.leave_field();
        self.chosen = Some(Chosen::Process(p.pid));
        self.asking = Some(Target { pid: p.pid, started: p.started, name: p.name.clone() });
    }

    /// Closes the actions, as when the focus leaves.
    pub fn leave(&mut self) {
        self.asking = None;
    }

    /// Says what went wrong, until the next key.
    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
    }

    /// What a process's row says it holds.
    fn memory(&self, p: &Process) -> u64 {
        self.shared.as_ref().and_then(|s| s.own.get(&(p.pid, p.started))).copied().unwrap_or(p.memory)
    }

    /// The rows listed: in their order, or the search's matches, best first.
    pub fn listed(&self, all: &[Process]) -> Vec<Row> {
        let libraries = self.shared.as_ref().map_or(&[][..], |s| &s.libraries);
        let figures = |row: Row| match row {
            Row::Process(i) => ((all[i].cpu, self.memory(&all[i])), all[i].pid as usize),
            Row::Library(i) => ((0.0, libraries[i].memory), i),
        };
        let processes = (0..all.len()).map(Row::Process);
        let mut listed: Vec<Row> = processes.chain((0..libraries.len()).map(Row::Library)).collect();
        listed.sort_by(|&a, &b| {
            let (a, b) = (figures(a), figures(b));
            self.order.compare(a.0, b.0).then(a.1.cmp(&b.1))
        });
        if self.reverse {
            listed.reverse();
        }
        if !self.prompt.searching() {
            return listed;
        }
        let texts = listed.iter().map(|&row| match row {
            Row::Process(i) => format!("{} {}", all[i].name, all[i].pid),
            Row::Library(i) => libraries[i].name.clone(),
        });
        fuzzy(texts, &self.prompt.query).into_iter().map(|at| listed[at]).collect()
    }

    /// What the highlight on `row` is on.
    fn choice(&self, row: Row, all: &[Process]) -> Option<Chosen> {
        match row {
            Row::Process(i) => Some(Chosen::Process(all[i].pid)),
            Row::Library(i) => Some(Chosen::Library(self.shared.as_ref()?.libraries[i].name.clone())),
        }
    }

    /// A key while the list has the focus. Returns what a letter of the open actions asks for, and whether the keybinds
    /// list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> (Option<Act>, bool) {
        if matches!(event, egui::Event::Key { pressed: true, .. }) {
            self.error = None;
        }
        if self.asking.is_some() {
            let picks = |c| ACTIONS.iter().find(|a| a.1 == c).map(|a| a.0);
            match card::letter(keys, event, &self.prompt, picks) {
                Letter::Pick(signal) => return (self.act(signal), false),
                Letter::Close => {
                    self.asking = None;
                    return (None, false);
                }
                Letter::Move => self.asking = None,
                Letter::Stay => return (None, false),
            }
        }
        match routing::list_event(keys, event, &mut self.prompt) {
            Listed::Sort(letter) => self.pick_sort(letter),
            Listed::Help => return (None, true),
            Listed::Options => self.wanted = self.prompt.item,
            Listed::Done => {}
        }
        (None, false)
    }

    fn act(&mut self, signal: Signal) -> Option<Act> {
        self.asking.take().map(|target| Act { target, signal })
    }

    /// A letter of the sort guide: inverts the order, or sorts anew. Closes the guide.
    fn pick_sort(&mut self, letter: char) {
        if letter == INVERT {
            self.reverse = !self.reverse;
        } else if letter == LIBRARIES {
            self.split = !self.split;
            // Figures without the libraries are wrong for a list that has them in the processes; the other way round
            // they do until the new ones come.
            if !self.split {
                self.shared = None;
            }
        } else if let Some(&(order, ..)) = SORTS.iter().find(|s| s.1 == letter) {
            (self.order, self.reverse) = (order, false);
        } else {
            return;
        }
        self.chosen = None;
        self.prompt.done_sorting();
    }

    /// Draws the card in `rect`. Returns what a click on an action asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place, reading: &Reading) -> Option<Act> {
        let Place { rect, keys, focused, help, .. } = place;
        let search = hub::search_rect(rect);
        let hint = hub::search_hint(reading.tasks, "task", "tasks");
        let shown = hub::search_field(ui, search, &mut self.prompt, "tasks", &hint, focused);
        // The names of the columns, and the list under them, start higher while the search is not shown.
        let lift = if shown { 0.0 } else { hub::PROMPT };
        let act = self.head(ui, rect, focused, lift);

        let bottom = hub::hints(ui, rect, &self.foot(keys, focused, help));

        let all = &reading.processes;
        let listed = self.listed(all);
        if self.asking.as_ref().is_some_and(|t| !all.iter().any(|p| (p.pid, p.started) == (t.pid, t.started))) {
            self.asking = None;
        }
        // The highlight goes with its process.
        let found =
            self.chosen.as_ref().and_then(|c| listed.iter().position(|&row| self.choice(row, all).as_ref() == Some(c)));
        self.prompt.keep_on(&mut self.chosen, |_| found);
        let before = self.prompt.selected;

        // Under the columns' names.
        let top = rect.top() + HEAD + 24.0 - lift;
        let room = Rect::from_min_max(pos2(search.left(), top), pos2(search.right(), bottom.max(top)));
        let mut list = hub::list_ui(ui, room, "tasks");
        let shared = self.shared.as_ref();
        let picked = card::list(&mut list, &mut self.prompt, &place, listed.len(), ROW, |ui, i, lit| match listed[i] {
            Row::Process(at) => {
                let p = &all[at];
                let memory = shared.and_then(|s| s.own.get(&(p.pid, p.started))).copied().unwrap_or(p.memory);
                row(ui, lit, &p.name, Figures::Process(p.cpu), memory)
            }
            Row::Library(at) => {
                // Listed only while there are some.
                let Some(l) = shared.and_then(|s| s.libraries.get(at)) else { return ui.response() };
                row(ui, lit, &l.name, Figures::Library(l.users), l.memory)
            }
        });
        if self.prompt.selected != before {
            self.chosen = listed.get(self.prompt.selected).and_then(|&row| self.choice(row, all));
        }
        let wanted = std::mem::take(&mut self.wanted).then_some(self.prompt.selected);
        // Nothing is done to a library.
        if let Some(&Row::Process(i)) = picked.or(wanted).and_then(|at| listed.get(at)) {
            self.ask(&all[i]);
            ui.ctx().request_repaint();
        }
        act
    }

    /// The keys at the column's foot as it is now.
    fn foot(&self, keys: &Keymap, focused: bool, help: bool) -> Vec<Hint<'static>> {
        // The open actions of a process take the keys, and carry theirs.
        if self.asking.is_some() {
            return Vec::new();
        }
        hub::foot(keys, Doing::of(&self.prompt, focused, help))
    }

    /// The line over the list: the columns' names, which order by a click, with their keys while the order is asked for
    /// and the column has the keys; or in its place the actions of a process, or what went wrong. The names stand over
    /// the list's columns.
    fn head(&mut self, ui: &mut Ui, rect: Rect, focused: bool, lift: f32) -> Option<Act> {
        let inner = rect.shrink2(vec2(hub::INSET, 0.0));
        let line = Rect::from_min_max(
            pos2(inner.left(), rect.top() + HEAD - 16.0 - lift),
            pos2(inner.right(), rect.top() + HEAD + 16.0 - lift),
        );
        let builder = UiBuilder::new().scope_id(ui.scope_id().with("tasks head")).max_rect(line);
        let mut head = ui.new_child(builder.layout(Layout::left_to_right(Align::Center)));
        head.spacing_mut().item_spacing.x = 8.0;
        ui.painter().hline(line.x_range(), line.bottom() - 1.0, Stroke::new(1.0, widgets::outline(ui)));
        if let Some(target) = self.asking.clone() {
            let names = ACTIONS.map(|(signal, letter, name)| (signal, letter, text::capitalized(name)));
            let chips =
                names.each_ref().map(|(signal, letter, name)| Chip::new(*signal, name).key(focused.then_some(*letter)));
            let picked = card::verbs(&mut head, &target.name, &target.pid.to_string(), &chips);
            return picked.and_then(|signal| self.act(signal));
        }
        if let Some(error) = &self.error {
            Say::Error(error).show(&mut head);
            return None;
        }
        let choosing = focused && self.prompt.mode == Mode::Sort;
        let dim = widgets::dim(&head);
        let mut picked = None;
        // The columns from the line's end, as the rows have them.
        let size = head.available_size();
        head.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing.x = widgets::PAD;
            ui.add_space(widgets::PAD);
            for ((order, letter, name), width) in SORTS.into_iter().zip([CPU_WIDTH, MEMORY_WIDTH]).rev() {
                let name = if name == "cpu" { "CPU".to_string() } else { text::capitalized(name) };
                let on = order == self.order;
                widgets::column(ui, width, |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let color = if on { widgets::ink(ui) } else { dim };
                    // Its key, where pressing it would change something: the order in use is picked again only to undo
                    // the invert.
                    let response = if choosing && (!on || self.reverse) {
                        let key = letter.to_uppercase().to_string();
                        let font = egui::FontId::proportional(12.0);
                        let job = widgets::marked(&key, &name, font, widgets::ink(ui), color, true);
                        ui.add(egui::Label::new(job).selectable(false).sense(Sense::click()))
                    } else {
                        let text = widgets::rich(ui, name, 12.0, Weight::Regular, color);
                        ui.add(egui::Label::new(text).selectable(false).sense(Sense::click()))
                    };
                    // The one listed by has the way it goes before it.
                    if on {
                        let way = if self.reverse { Glyph::Up } else { Glyph::Down };
                        widgets::icon(ui, way, 11.0, color);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        picked = Some(letter);
                    }
                });
            }
            widgets::leading(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(widgets::PAD);
                if choosing {
                    let chips = [(INVERT, "Invert"), (LIBRARIES, "Libs")]
                        .map(|(letter, name)| Chip::new(letter, name).key(letter));
                    picked = card::chips(ui, &chips).or(picked);
                } else {
                    let name = if self.split && !self.has_shares() { "Name · reading libraries…" } else { "Name" };
                    widgets::label(ui, name, 12.0, Weight::Regular, dim);
                }
            });
        });
        if let Some(letter) = picked {
            self.pick_sort(letter);
            ui.ctx().request_repaint();
        }
        None
    }
}

/// What a row says between its name and its memory.
enum Figures {
    /// A process's share of the processors.
    Process(f32),
    /// How many processes have the library; 0 says nothing.
    Library(usize),
}

/// One row: its name, a process's share of the processors with a bar or a library's users, and its memory.
fn row(ui: &mut Ui, lit: bool, name: &str, figures: Figures, memory: u64) -> egui::Response {
    widgets::item(ui, ROW, lit, |row| {
        let (ink, dim, soft) = (widgets::ink(row), widgets::dim(row), widgets::soft(row));
        widgets::column(row, MEMORY_WIDTH, |ui| {
            widgets::label(ui, text::size(memory * 1024), 14.0, Weight::Regular, soft);
        });
        widgets::column(row, CPU_WIDTH, |ui| match figures {
            Figures::Process(cpu) => {
                widgets::label(ui, format!("{:.1}%", cpu * 100.0), 14.0, Weight::Regular, soft);
            }
            Figures::Library(0) => {}
            Figures::Library(users) => {
                let users = format!("{users} process{}", if users == 1 { "" } else { "es" });
                widgets::label(ui, users, 12.0, Weight::Regular, dim);
            }
        });
        // A short bar next to the figures: the name has the rest. Loads are small shares of all the processors: the bar
        // is full at a tenth.
        widgets::column(row, 56.0, |ui| {
            if let Figures::Process(cpu) = figures {
                widgets::bar(ui, 56.0, cpu * 11.0, ink);
            }
        });
        widgets::leading(row, |ui| {
            widgets::label(ui, name, 14.0, Weight::Regular, ink);
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system;
    use egui::{Event, Key};

    fn process(pid: u32, name: &str, cpu: f32, memory: u64) -> Process {
        Process { pid, started: 7, name: name.into(), cpu, memory }
    }

    fn press(tasks: &mut Tasks, key: Key) -> Option<Act> {
        let modifiers = Default::default();
        let event = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        tasks.event(&event, &Keymap::default()).0
    }

    fn all() -> Vec<Process> {
        vec![process(1, "firefox", 0.1, 900), process(2, "rio", 0.3, 100), process(3, "mpd", 0.2, 500)]
    }

    /// The listed rows: a process by its pid, a library as 100 and its position.
    fn rows(tasks: &Tasks) -> Vec<u32> {
        let all = all();
        let pid = |row| match row {
            Row::Process(i) => all[i].pid,
            Row::Library(i) => 100 + i as u32,
        };
        tasks.listed(&all).into_iter().map(pid).collect()
    }

    #[test]
    fn the_libraries_are_listed_apart_only_when_asked_for() {
        let library = system::Library { name: "libLLVM.so".into(), memory: 600, users: 2 };
        let split = Split { apart: true, libraries: vec![library], own: [((1, 7), 200)].into() };
        let whole = Split { own: [((1, 7), 400)].into(), ..Default::default() };
        let mut tasks = Tasks::default();
        tasks.got(split.clone());
        assert!(!tasks.has_shares(), "not by default");
        // By default a process has its share of what it has with others.
        tasks.got(whole.clone());
        assert_eq!(rows(&tasks), [3, 1, 2]);
        tasks.prompt.mode = Mode::Sort;
        press(&mut tasks, Key::L);
        assert!(tasks.split && !tasks.has_shares());
        tasks.got(whole);
        assert!(!tasks.has_shares(), "asked for before");
        tasks.got(split);
        // Firefox has 200 of its own, and the process that could not be read what it had.
        assert_eq!(rows(&tasks), [100, 3, 1, 2]);
        tasks.reset();
        assert!(tasks.split && tasks.has_shares(), "kept until read anew");
        tasks.pick_sort(LIBRARIES);
        assert!(!tasks.split);
        assert_eq!(rows(&tasks), [1, 3, 2]);
    }

    #[test]
    fn the_columns_names_end_where_their_figures_do_at_any_zoom() {
        for zoom in [1.0, 1.25] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let card = Rect::from_min_size(pos2(0.0, 0.0), vec2(556.0, 800.0));
            let reading = Reading { processes: all(), ..Default::default() };
            let mut tasks = Tasks::default();
            // A screen that holds the whole card at any of the zooms.
            let screen = Rect::from_min_size(card.min, card.size() * 2.0);
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                let keys = Keymap::default();
                tasks.show(
                    ui,
                    Place { rect: card, keys: &keys, focused: false, pointed: false, help: false },
                    &reading,
                );
            });
            output.textures_delta.clear();
            let right = |text: &str| {
                let drawn = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.x + t.galley.rect.right()),
                    _ => None,
                });
                drawn.unwrap_or_else(|| panic!("{text} is not drawn"))
            };
            assert!((right("CPU") - right("30.0%")).abs() < 1.0, "at {zoom}");
            assert!((right("Memory") - right(&text::size(900 * 1024))).abs() < 1.0, "at {zoom}");
        }
    }

    #[test]
    fn listed_by_the_processor_or_the_memory_inverted_and_searched() {
        let mut tasks = Tasks::default();
        assert!(tasks.prompt.takes_text());
        assert_eq!(rows(&tasks), [1, 3, 2]);
        tasks.pick_sort('c');
        assert_eq!(rows(&tasks), [2, 3, 1]);
        tasks.pick_sort('m');
        tasks.pick_sort(INVERT);
        assert_eq!(rows(&tasks), [2, 3, 1]);
        tasks.prompt.open_search();
        tasks.prompt.query = "mpd".into();
        assert_eq!(rows(&tasks), [3]);
    }

    #[test]
    fn an_action_takes_its_own_letter_and_is_about_the_process_asked_for() {
        let mut tasks = Tasks::default();
        tasks.ask(&all()[1]);
        // Enter again, and the keys that move and search, end nothing.
        for key in [Key::Enter, Key::F, Key::K] {
            assert_eq!(press(&mut tasks, key), None);
        }
        assert!(tasks.asking().is_none(), "a move gives the actions up");
        tasks.ask(&all()[1]);
        let act = press(&mut tasks, Key::T).unwrap();
        assert_eq!((act.target.pid, act.signal), (2, Signal::Terminate));
        assert!(tasks.asking().is_none());
        tasks.ask(&all()[0]);
        assert_eq!(press(&mut tasks, Key::X).map(|a| a.signal), Some(Signal::Kill));
        tasks.ask(&all()[0]);
        press(&mut tasks, Key::Escape);
        assert_eq!(press(&mut tasks, Key::T), None);
    }
}
