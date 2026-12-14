//! The machine's processes, in the hub's third column: how many there are and how long it is up, the busiest first or the
//! largest, searched and sorted as any list, and one of them ended. Enter or a click on a process (or the options key)
//! opens what can be done to it in the head; a letter does it, so no single key ends anything. Ported from
//! `deskkit/mockup/free/filled.html`.
//!
//! The highlight belongs to a process, not to a place: when the list is sorted again by a new reading it goes with it.
//! This module asks ([`Act`]); the app sends the signal.

use crate::{
    glyph::Glyph,
    hub::{self, At, Doing, Hint, Pen},
    items,
    keys::Keymap,
    monitor,
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    search::fuzzy,
    system::{self, Process, ProcessOrder, Reading, Split},
    theme::{self, oled},
};
use egui::{Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The sort letters of the processes' orders, and their names.
pub const SORTS: [(ProcessOrder, char, &str); 2] =
    [(ProcessOrder::Cpu, 'c', "cpu"), (ProcessOrder::Memory, 'm', "memory")];
/// The sort letter that lists the shared libraries apart from the processes, and back. While the order is asked for the
/// letters do not move, so `l` is free for it.
pub const LIBRARIES: char = 'l';
/// The letters of what can be done to a process. Neither is a key that moves or searches.
pub const ACTIONS: [(Signal, char, &str); 2] = [(Signal::Terminate, 't', "terminate"), (Signal::Kill, 'x', "kill")];

/// A row's height, and where the columns end, from the row's right edge.
const ROW: f32 = 36.0;
const CPU: f32 = 106.0;
const MEMORY: f32 = 12.0;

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
        prompt.open_search();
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
            if crate::input::plain(event, egui::Key::Escape) {
                self.asking = None;
                return (None, false);
            }
            if let Some(letter) = crate::input::typed(event)
                && let Some(&(signal, ..)) = ACTIONS.iter().find(|a| a.1 == letter)
            {
                return (self.act(signal), false);
            }
            match routing::command(keys, event, Some(&self.prompt)) {
                // A second Enter does nothing; a move gives the actions up and moves.
                routing::Command::Move(crate::nav::Nav::Enter) => return (None, false),
                routing::Command::Move(_) => self.asking = None,
                _ => return (None, false),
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

    /// Draws the card in `rect`: `scale` is the draft's unit for the card, `unit` for what is listed. Returns what a
    /// click on an action asks for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        scale: f32,
        unit: f32,
        keys: &Keymap,
        reading: &Reading,
        focused: bool,
        pointed: bool,
        help: bool,
    ) -> Option<Act> {
        let pen = Pen::new(ui, scale);
        let beside = format!("{} tasks · up {}", reading.tasks, monitor::duration(reading.uptime));
        pen.title(rect, "Processes", &beside, focused);
        let typed = focused && self.prompt.takes_text();
        let room = hub::search_frame(&pen, rect, typed);
        let font = pen.font(14.0, Weight::Regular);
        self.prompt.search_box(ui, "tasks", room, font, "Search processes…", focused);
        let act = self.head(ui, &pen, rect, unit, focused);

        let bottom = hub::hints(&pen, rect, &self.foot(keys, focused, help));

        let all = &reading.processes;
        let listed = self.listed(all);
        if self.asking.as_ref().is_some_and(|t| !all.iter().any(|p| (p.pid, p.started) == (t.pid, t.started))) {
            self.asking = None;
        }
        // The highlight goes with its process.
        if self.prompt.top {
            self.chosen = None;
        }
        if let Some(chosen) = &self.chosen
            && let Some(at) = listed.iter().position(|&row| self.choice(row, all).as_ref() == Some(chosen))
            && at != self.prompt.selected
        {
            (self.prompt.selected, self.prompt.reveal) = (at, true);
        }
        let before = self.prompt.selected;

        // Level with the first app.
        let top = rect.top() + 145.0 * scale;
        let room = Rect::from_min_max(
            pos2(rect.left() + 17.0 * scale, top),
            pos2(rect.right() - 17.0 * scale, bottom.max(top)),
        );
        let mut list = hub::list_ui(ui, room, "tasks");
        let height = ROW * unit;
        let size = height / theme::metrics(ui.ctx()).row;
        let lit = focused && self.prompt.item;
        let shared = self.shared.as_ref();
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            match listed[i] {
                Row::Process(at) => {
                    let p = &all[at];
                    let memory = shared.and_then(|s| s.own.get(&(p.pid, p.started))).copied().unwrap_or(p.memory);
                    row(ui, unit, lit, &p.name, Figures::Process(p.cpu), memory)
                }
                Row::Library(at) => {
                    // Listed only while there are some.
                    let Some(l) = shared.and_then(|s| s.libraries.get(at)) else { return ui.response() };
                    row(ui, unit, lit, &l.name, Figures::Library(l.users), l.memory)
                }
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
    /// and the column has the keys;
    /// or in its place the actions of a process, or what went wrong. The names stand over the list's columns, which are
    /// laid out in the list's `unit`: it follows the UI zoom, the card does not.
    fn head(&mut self, ui: &mut Ui, pen: &Pen, rect: Rect, unit: f32, focused: bool) -> Option<Act> {
        let u = pen.unit;
        // Level with the apps' sort chips.
        let y = rect.top() + 121.0 * u;
        let (left, right) = (rect.left() + 17.0 * u + 12.0 * unit, rect.right() - 17.0 * u - 12.0 * unit);
        pen.line(pos2(rect.left() + 17.0 * u, y + 15.0 * u), pos2(rect.right() - 17.0 * u, y + 15.0 * u));
        if let Some(target) = self.asking.clone() {
            let room = rect.width() * 0.3;
            let used = pen.text(pos2(left, y), At::Left, &target.name, 14.0, Weight::Medium, oled::INK, room);
            let pid = target.pid.to_string();
            let mut x = left + used + 8.0 * u;
            x += pen.text(pos2(x, y), At::Left, &pid, 14.0, Weight::Regular, oled::DIM, room) + 16.0 * u;
            let mut act = None;
            // A little smaller than the chips elsewhere, to stay between the lines.
            let small = Pen { unit: u * 0.85, ..pen.clone() };
            for (signal, letter, name) in ACTIONS {
                let name = crate::text::capitalized(name);
                let key = focused.then_some(letter);
                let (clicked, width) = hub::chip(ui, &small, pos2(x, y), &name, &name, key, false);
                x += width + 8.0 * u;
                if clicked {
                    act = self.act(signal);
                }
            }
            return act;
        }
        if let Some(error) = &self.error {
            let color = ui.visuals().error_fg_color;
            pen.text(pos2(left, y), At::Left, error, 12.0, Weight::Regular, color, right - left);
            return None;
        }
        let choosing = focused && self.prompt.mode == Mode::Sort;
        let mut picked = None;
        if choosing {
            let key = INVERT.to_uppercase().to_string();
            let width = pen.pill(pos2(left, y), &key, "Invert");
            let area = Rect::from_min_size(pos2(left, y - 13.0 * u), vec2(width, 26.0 * u));
            let response = ui.interact(area, ui.scope_id().with(("order", INVERT)), Sense::click());
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(INVERT);
            }
            let at = pos2(left + width + 8.0 * u, y);
            let key = LIBRARIES.to_uppercase().to_string();
            let width = pen.pill(at, &key, "Libs");
            let area = Rect::from_min_size(pos2(at.x, y - 13.0 * u), vec2(width, 26.0 * u));
            let response = ui.interact(area, ui.scope_id().with(("order", LIBRARIES)), Sense::click());
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(LIBRARIES);
            }
        } else {
            let name = if self.split && !self.has_shares() { "Name · reading libraries…" } else { "Name" };
            pen.text(pos2(left, y), At::Left, name, 12.0, Weight::Regular, oled::DIM, rect.width() * 0.5);
        }
        for ((order, letter, _), (name, inset)) in SORTS.into_iter().zip([("CPU", CPU), ("Memory", MEMORY)]) {
            let end = pos2(rect.right() - 17.0 * u - inset * unit, y);
            let on = order == self.order;
            let color = if on { oled::INK } else { oled::DIM };
            // The name ends where the figures under it do, so the one listed by has the way it goes before it.
            // Its key, where pressing it would change something: the order in use is picked again only to undo the invert.
            let mut width = if choosing && (!on || self.reverse) {
                let key = letter.to_uppercase().to_string();
                let text = pen.marked(&key, name, 12.0, Weight::Regular);
                let size = text.size();
                pen.painter.galley(end - vec2(size.x, size.y / 2.0), text, color);
                size.x
            } else {
                pen.text(end, At::Right, name, 12.0, Weight::Regular, color, rect.width())
            };
            if on {
                let way = if self.reverse { Glyph::Up } else { Glyph::Down };
                pen.glyph(way, end - vec2(width + 9.0 * u, 0.0), 11.0, color);
                width += 14.0 * u;
            }
            let area = Rect::from_min_max(end - vec2(70.0, 13.0) * u, end + vec2(4.0, 13.0) * u);
            let response = ui.interact(area, ui.scope_id().with(("order", letter)), Sense::click());
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(letter);
            }
        }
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
fn row(ui: &mut Ui, unit: f32, lit: bool, name: &str, figures: Figures, memory: u64) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 8.0, oled::RAISE);
    }
    let y = row.center().y;
    let right = |inset: f32| pos2(row.right() - inset * unit, y);
    let left = row.left() + 12.0 * unit;
    // A short bar next to the figures: the name has the rest.
    let bar_left = row.right() - 224.0 * unit;
    let name_room = bar_left - left - 12.0 * unit;
    pen.text(pos2(left, y), At::Left, name, 14.0, Weight::Regular, oled::INK, name_room);
    match figures {
        Figures::Process(cpu) => {
            if bar_left > left {
                let max = pos2(bar_left + 56.0 * unit, y + 3.0 * unit);
                // Loads are small shares of all the processors: the bar is full at a tenth.
                pen.bar(Rect::from_min_max(pos2(bar_left, y - 3.0 * unit), max), cpu * 11.0);
            }
            let cpu = format!("{:.1}%", cpu * 100.0);
            pen.text(right(CPU), At::Right, &cpu, 14.0, Weight::Regular, oled::SOFT, row.width());
        }
        Figures::Library(0) => {}
        Figures::Library(users) => {
            let users = format!("{users} process{}", if users == 1 { "" } else { "es" });
            pen.text(right(CPU), At::Right, &users, 12.0, Weight::Regular, oled::DIM, row.width());
        }
    }
    pen.text(right(MEMORY), At::Right, &system::human(memory), 14.0, Weight::Regular, oled::SOFT, row.width());
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        for unit in [1.0, 1.25] {
            let ctx = egui::Context::default();
            let card = Rect::from_min_size(pos2(0.0, 0.0), vec2(556.0, 800.0));
            let reading = Reading { processes: all(), ..Default::default() };
            let mut tasks = Tasks::default();
            let input = egui::RawInput { screen_rect: Some(card), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                tasks.show(ui, card, 1.0, unit, &Keymap::default(), &reading, false, false, false);
            });
            output.textures_delta.clear();
            let right = |text: &str| {
                let drawn = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.x + t.galley.size().x),
                    _ => None,
                });
                drawn.unwrap_or_else(|| panic!("{text} is not drawn"))
            };
            assert!((right("CPU") - right("30.0%")).abs() < 1.0, "at {unit}");
            assert!((right("Memory") - right(&system::human(900))).abs() < 1.0, "at {unit}");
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
