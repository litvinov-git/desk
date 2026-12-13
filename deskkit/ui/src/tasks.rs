//! The machine's processes, in the hub's third column: how many there are and how long it is up, the busiest first or the
//! largest, searched and sorted as any list, and one of them ended. Enter or a click on a process (or the options key)
//! opens what can be done to it in the head; a letter does it, so no single key ends anything. Ported from
//! `deskkit/mockup/free/filled.html`.
//!
//! The highlight belongs to a process, not to a place: when the list is sorted again by a new reading it goes with it.
//! This module asks ([`Act`]); the app sends the signal.

use crate::{
    glyph::{self, Glyph},
    items,
    keys::Keymap,
    monitor,
    prompt::{INVERT, Mode, Prompt},
    routing::{self, Listed},
    search::fuzzy,
    system::{self, Process, ProcessOrder, Reading},
    theme::{self, quiet},
    widgets::{entry, guide},
};
use egui::{Align, Align2, Color32, FontId, Layout, Painter, Rect, Sense, Ui, UiBuilder, pos2, text::LayoutJob, vec2};

/// The sort letters of the processes' orders, and their names.
pub const SORTS: [(ProcessOrder, char, &str); 2] =
    [(ProcessOrder::Cpu, 'c', "cpu"), (ProcessOrder::Memory, 'm', "memory")];
/// The letters of what can be done to a process. Neither is a key that moves or searches.
pub const ACTIONS: [(Signal, char, &str); 2] = [(Signal::Terminate, 't', "terminate"), (Signal::Kill, 'x', "kill")];

/// Where the head's line and the list are, at the draft's scale, and a row's height.
const HEAD: f32 = 80.0;
const LIST: f32 = 97.0;
const FOOT: f32 = 76.0;
const ROW: f32 = 39.5;
/// The text's size.
const TEXT: f32 = 17.8;
/// The room beside the text for the plate, and for the column glyphs in the head.
const PAD: f32 = 12.0;
const COLUMNS: f32 = 170.0;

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
    fn default() -> Self {
        Self {
            prompt: Prompt::lit(),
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
    /// Nothing open, the highlight at the top. The order stays.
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

    /// Draws the column in `rect`: `scale` is the draft's unit for the places, `unit` for what is listed. Returns what a
    /// click on an action asks for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        scale: f32,
        unit: f32,
        reading: &Reading,
        focused: bool,
        pointed: bool,
    ) -> Option<Act> {
        let act = self.head(ui, rect, scale, unit, reading, focused);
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

        let top = rect.top() + LIST * scale;
        let bottom = (rect.bottom() - FOOT * scale).max(top);
        let room = Rect::from_min_max(pos2(rect.left() - PAD * unit, top), pos2(rect.right() + PAD * unit, bottom));
        // Its own id, or it would share its scroll position with a list beside it.
        let builder = UiBuilder::new().id_salt("tasks").max_rect(room).layout(Layout::top_down(Align::Min));
        let mut list = ui.new_child(builder);
        list.spacing_mut().item_spacing.y = 0.0;
        let height = ROW * unit;
        let size = height / theme::metrics(ui.ctx()).row;
        let family = theme::figtree(ui.ctx(), 400);
        let lit = focused && self.prompt.item;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            row(ui, &family, unit, height, lit, &all[listed[i]])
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

    /// The head's line: the tasks and the uptime, or in their place the search, the sort guide, the actions of a process
    /// or what went wrong; and the columns' glyphs, which order by a click.
    fn head(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        scale: f32,
        unit: f32,
        reading: &Reading,
        focused: bool,
    ) -> Option<Act> {
        let painter = ui.painter().clone();
        let family = theme::figtree(ui.ctx(), 400);
        let y = rect.top() + HEAD * scale;
        let size = TEXT * unit;
        for (order, mark, inset) in
            [(ProcessOrder::Cpu, Glyph::Cpu, 132.0), (ProcessOrder::Memory, Glyph::Memory, 26.0)]
        {
            let at = pos2(rect.right() - inset * unit, y);
            let area = Rect::from_center_size(at, vec2(52.0, 30.0) * unit);
            let response = ui.interact(area, ui.scope_id().with(("order", inset as i32)), Sense::click());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            let color = if order == self.order || response.hovered() { quiet::INK } else { quiet::DIM };
            glyph::paint(&painter, mark, at, 20.0 * unit, color);
            if response.clicked() {
                (self.order, self.reverse, self.chosen) = (order, false, None);
                ui.ctx().request_repaint();
            }
        }

        let left = Rect::from_min_max(
            pos2(rect.left(), y - 14.0 * unit),
            pos2(rect.right() - COLUMNS * unit, y + 30.0 * unit),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
        child.style_mut().text_styles.values_mut().for_each(|f| f.size = size);
        child.spacing_mut().item_spacing.x = 8.0 * unit;
        let text = |painter: &Painter, x: f32, s: &str, color: Color32, room: f32| {
            let mut job = LayoutJob::simple_singleline(s.into(), FontId::new(size, family.clone()), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
            let galley = painter.layout_job(job);
            let width = galley.size().x;
            painter.galley(pos2(x, y - galley.size().y / 2.0), galley, color);
            width
        };
        if let Some(target) = self.asking.clone() {
            // The name and the pid, then the two letters.
            let mut used = text(&painter, left.left(), &target.name, quiet::INK, left.width() * 0.3) + 8.0 * unit;
            used += text(&painter, left.left() + used, &target.pid.to_string(), quiet::DIM, left.width());
            let rest = Rect::from_min_max(pos2(left.left() + used + 8.0 * unit, left.top()), left.max);
            let mut rest = child.new_child(UiBuilder::new().max_rect(rest).layout(Layout::top_down(Align::Min)));
            let entries = ACTIONS.map(|(_, letter, name)| entry(&letter.to_string(), name, false));
            return guide(&mut rest, &entries, false).and_then(|n| self.act(ACTIONS[n].0));
        }
        if let Some(error) = &self.error {
            text(&painter, left.left(), error, child.visuals().error_fg_color, left.width());
        } else if self.prompt.mode == Mode::Idle {
            let count = format!("{} tasks", reading.tasks);
            let mut x = left.left() + text(&painter, left.left(), &count, quiet::DIM, left.width()) + 30.0 * unit;
            glyph::paint(&painter, Glyph::Clock, pos2(x, y), 18.0 * unit, quiet::DIM);
            x += 18.0 * unit;
            text(&painter, x, &monitor::duration(reading.uptime), quiet::DIM, left.right() - x);
        } else {
            let sorts: Vec<_> = SORTS
                .map(|(order, letter, name)| entry(&letter.to_string(), name, order == self.order))
                .into_iter()
                .chain([entry(&INVERT.to_string(), "invert", self.reverse)])
                .collect();
            if let Some(letter) = self.prompt.controls(&mut child, "tasks", &sorts, focused) {
                self.pick_sort(letter);
            }
        }
        None
    }
}

/// One process: its name, the processors' share and the memory.
fn row(ui: &mut Ui, family: &egui::FontFamily, unit: f32, height: f32, lit: bool, p: &Process) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let painter = ui.painter();
    if lit {
        painter.rect_filled(row, 0.0, quiet::PLATE);
    }
    let font = FontId::new(TEXT * unit, family.clone());
    let (left, right, y) = (row.left() + PAD * unit, row.right() - PAD * unit, row.center().y);
    let mut job = LayoutJob::simple_singleline(p.name.clone(), font.clone(), quiet::INK);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left - 210.0 * unit).max(0.0));
    let galley = painter.layout_job(job);
    painter.galley(pos2(left, y - galley.size().y / 2.0), galley, quiet::INK);
    let cpu = format!("{:.1}%", p.cpu * 100.0);
    painter.text(pos2(right - 115.0 * unit, y), Align2::RIGHT_CENTER, cpu, font.clone(), quiet::DIM);
    painter.text(pos2(right, y), Align2::RIGHT_CENTER, system::human(p.memory), font, quiet::DIM);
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
    fn listed_by_the_processor_or_the_memory_inverted_and_searched() {
        let mut tasks = Tasks::default();
        assert_eq!(tasks.listed(&all()), [1, 2, 0]);
        tasks.pick_sort('m');
        assert_eq!(tasks.listed(&all()), [0, 2, 1]);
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
