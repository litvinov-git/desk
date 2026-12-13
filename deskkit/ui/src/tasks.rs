//! The machine's processes, in the hub's third column: how many there are and how long it is up, the busiest first or the
//! largest, searched and sorted as any list, and one of them ended. Enter or a click on a process (or the options key)
//! opens what can be done to it in the head; a letter does it, so no single key ends anything. Ported from
//! `deskkit/mockup/free/filled.html`.
//!
//! The highlight belongs to a process, not to a place: when the list is sorted again by a new reading it goes with it.
//! This module asks ([`Act`]); the app sends the signal.

use crate::{
    glyph::Glyph,
    hub::{self, At, Doing, Foot, Hint, Pen},
    items,
    keys::Keymap,
    monitor,
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    search::fuzzy,
    system::{self, Process, ProcessOrder, Reading},
    theme::{self, oled},
};
use egui::{Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The sort letters of the processes' orders, and their names.
pub const SORTS: [(ProcessOrder, char, &str); 2] =
    [(ProcessOrder::Cpu, 'c', "cpu"), (ProcessOrder::Memory, 'm', "memory")];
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

/// The processes' list and its state.
pub struct Tasks {
    pub prompt: Prompt,
    pub order: ProcessOrder,
    /// That order is inverted.
    pub reverse: bool,
    /// The process the highlight was put on; without one it stays on the first row.
    chosen: Option<u32>,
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
            chosen: None,
            asking: None,
            wanted: false,
            error: None,
        }
    }
}

impl Tasks {
    /// An empty search, the highlight at the top. The order stays.
    pub fn reset(&mut self) {
        *self = Self { order: self.order, reverse: self.reverse, ..Self::default() };
        self.prompt.top = true;
    }

    /// The process whose actions are open.
    pub fn asking(&self) -> Option<&Target> {
        self.asking.as_ref()
    }

    /// Opens the actions of a process.
    pub fn ask(&mut self, p: &Process) {
        // The letters of the actions are not typed into the search.
        self.prompt.leave_field();
        self.chosen = Some(p.pid);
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

    /// The processes listed, as positions in `all`: in their order, or the search's matches, best first.
    pub fn listed(&self, all: &[Process]) -> Vec<usize> {
        let mut listed: Vec<usize> = (0..all.len()).collect();
        listed.sort_by(|&a, &b| self.order.compare(&all[a], &all[b]).then(all[a].pid.cmp(&all[b].pid)));
        if self.reverse {
            listed.reverse();
        }
        if !self.prompt.searching() {
            return listed;
        }
        let texts = listed.iter().map(|&i| format!("{} {}", all[i].name, all[i].pid));
        fuzzy(texts, &self.prompt.query).into_iter().map(|at| listed[at]).collect()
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
        pen.card(rect, focused);
        let beside = format!("{} tasks · up {}", reading.tasks, monitor::duration(reading.uptime));
        pen.title(rect, "Processes", &beside);
        let typed = focused && self.prompt.takes_text();
        let room = hub::search_frame(&pen, rect, typed, &keys.search.label());
        let font = pen.font(14.0, Weight::Regular);
        self.prompt.search_box(ui, "tasks", room, font, "Search processes…", focused);
        let act = self.head(ui, &pen, rect, unit);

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
        if let Some(at) = self.chosen.and_then(|pid| listed.iter().position(|&i| all[i].pid == pid))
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
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            row(ui, unit, lit, &all[listed[i]])
        });
        if self.prompt.selected != before {
            self.chosen = listed.get(self.prompt.selected).map(|&i| all[i].pid);
        }
        let wanted = std::mem::take(&mut self.wanted).then_some(self.prompt.selected);
        if let Some(&i) = picked.or(wanted).and_then(|at| listed.get(at)) {
            self.ask(&all[i]);
            ui.ctx().request_repaint();
        }
        act
    }

    /// The keys that do something as the column is now.
    fn foot(&self, keys: &Keymap, focused: bool, help: bool) -> Vec<Hint<'static>> {
        let [_, (_, left), _, (_, right)] = keys.focus();
        // The open actions of a process take its keys.
        if focused && !help && self.asking.is_some() {
            let key = |letter: char| vec![letter.to_uppercase().to_string()];
            let mut hints: Vec<Hint> =
                vec![(key(ACTIONS[0].1), "Terminate"), (key(ACTIONS[1].1), "Kill"), (vec!["Esc".into()], "Cancel")];
            hints.push((hub::caps(&left), "Apps"));
            return hints;
        }
        let doing = Doing::of(&self.prompt, focused, help);
        let of = Foot {
            enter: "Actions",
            here: (hub::caps(&right), "Processes"),
            there: (hub::caps(&left), "Apps"),
            sorts: &[(SORTS[0].1, "CPU"), (SORTS[1].1, "Memory")],
        };
        hub::foot(keys, doing, &of)
    }

    /// The line over the list: the columns' names, which order by a click, with their keys while the order is asked for;
    /// or in its place the actions of a process, or what went wrong. The names stand over the list's columns, which are
    /// laid out in the list's `unit`: it follows the UI zoom, the card does not.
    fn head(&mut self, ui: &mut Ui, pen: &Pen, rect: Rect, unit: f32) -> Option<Act> {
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
                let (clicked, width) = hub::chip(ui, &small, pos2(x, y), &name, &name, Some(letter), false);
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
        let choosing = self.prompt.mode == Mode::Sort;
        let mut picked = None;
        if choosing {
            let key = INVERT.to_uppercase().to_string();
            let width = pen.cap(pos2(left, y), &key);
            let name = if self.reverse { "Inverted" } else { "Invert" };
            let at = pos2(left + width + 6.0 * u, y);
            pen.text(at, At::Left, name, 12.0, Weight::Regular, oled::DIM, rect.width());
        } else {
            pen.text(pos2(left, y), At::Left, "Name", 12.0, Weight::Regular, oled::DIM, rect.width());
        }
        for ((order, letter, _), (name, inset)) in SORTS.into_iter().zip([("CPU", CPU), ("Memory", MEMORY)]) {
            let end = pos2(rect.right() - 17.0 * u - inset * unit, y);
            let on = order == self.order;
            let color = if on { oled::INK } else { oled::DIM };
            // The name ends where the figures under it do, so the one listed by has the way it goes before it.
            let mut width = pen.text(end, At::Right, name, 12.0, Weight::Regular, color, rect.width());
            if on {
                let way = if self.reverse { Glyph::Up } else { Glyph::Down };
                pen.glyph(way, end - vec2(width + 9.0 * u, 0.0), 11.0, color);
                width += 14.0 * u;
            }
            if choosing {
                pen.cap_to(end - vec2(width + 6.0 * u, 0.0), &letter.to_uppercase().to_string());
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

/// One process: its name, a bar of its share of the processors, that share and its memory.
fn row(ui: &mut Ui, unit: f32, lit: bool, p: &Process) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 10.0, oled::RAISE);
    }
    let y = row.center().y;
    let right = |inset: f32| pos2(row.right() - inset * unit, y);
    let left = row.left() + 12.0 * unit;
    // A short bar next to the figures: the name has the rest.
    let bar_left = row.right() - 224.0 * unit;
    let name_room = bar_left - left - 12.0 * unit;
    pen.text(pos2(left, y), At::Left, &p.name, 14.0, Weight::Regular, oled::INK, name_room);
    if bar_left > left {
        let bar = Rect::from_min_max(pos2(bar_left, y - 3.0 * unit), pos2(bar_left + 56.0 * unit, y + 3.0 * unit));
        // Loads are small shares of all the processors: the bar is full at a tenth.
        pen.bar(bar, p.cpu * 11.0);
    }
    let cpu = format!("{:.1}%", p.cpu * 100.0);
    pen.text(right(CPU), At::Right, &cpu, 14.0, Weight::Regular, oled::SOFT, row.width());
    pen.text(right(MEMORY), At::Right, &system::human(p.memory), 14.0, Weight::Regular, oled::SOFT, row.width());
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
        assert_eq!(tasks.listed(&all()), [0, 2, 1]);
        tasks.pick_sort('c');
        assert_eq!(tasks.listed(&all()), [1, 2, 0]);
        tasks.pick_sort('m');
        tasks.pick_sort(INVERT);
        assert_eq!(tasks.listed(&all()), [1, 2, 0]);
        tasks.prompt.open_search();
        tasks.prompt.query = "mpd".into();
        assert_eq!(tasks.listed(&all()), [2]);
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
