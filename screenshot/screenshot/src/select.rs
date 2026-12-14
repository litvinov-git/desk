//! What the overlay has chosen, and how keys and the pointer change it. No Wayland here: monitors and windows are
//! rectangles, keys are egui events, so it is unit tested.
//!
//! All rectangles and points are a monitor's own logical pixels, from its top left corner.

use deskkit::{
    capture::{Action, Binds, Target},
    input::{self, Pressed},
    keys::Keymap,
    nav::Direction,
};
use egui::{Event, Key, Modifiers};

use crate::image::Rect;

/// How far a motion key moves or resizes a region, and with Ctrl.
const STEP: i32 = 20;
const FINE: i32 = 1;
/// A press that moves less than this is a click, not a drag. A drag takes its region at once, so a shaky click must not
/// count as one.
const DRAG: f64 = 8.0;

/// A monitor: its place among the others and its size.
#[derive(Clone, Copy)]
pub struct Monitor {
    pub position: (i32, i32),
    pub size: (i32, i32),
}

/// A shown window.
#[derive(Clone, Copy)]
pub struct Window {
    pub monitor: usize,
    pub rect: Rect,
    pub focused: bool,
}

/// What the user decided, if anything yet.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Choosing,
    /// The monitor, and the part of it; `None` is all of it.
    Take(usize, Option<Rect>),
    Cancel,
}

struct Drag {
    monitor: usize,
    from: (f64, f64),
    moved: bool,
    /// It has drawn a region.
    made: bool,
}

pub struct Select {
    monitors: Vec<Monitor>,
    windows: Vec<Window>,
    target: Target,
    /// The monitor lit when choosing a whole one.
    monitor: usize,
    window: usize,
    /// The focused window (or the first one of the active monitor): what `w` means with no window lit.
    focused: usize,
    /// What is lit was lit by the pointer resting on it, so Esc cancels rather than stepping back.
    pointed: bool,
    /// The last region, kept when stepping back so that it can be returned to.
    region: Option<(usize, Rect)>,
    /// A region was asked for, or a drag was kept: further drags draw it anew, and it is taken only when confirmed.
    adjusting: bool,
    drag: Option<Drag>,
}

impl Select {
    pub fn new(monitors: Vec<Monitor>, windows: Vec<Window>, active: usize) -> Self {
        let monitor = active.min(monitors.len().saturating_sub(1));
        // Windows too small to see on their monitor, or on none, are no use.
        let windows: Vec<_> = windows
            .into_iter()
            .filter(|w| monitors.get(w.monitor).is_some_and(|m| w.rect.clipped(m.size.0, m.size.1).is_some()))
            .collect();
        let window = windows
            .iter()
            .position(|w| w.focused)
            .or_else(|| windows.iter().position(|w| w.monitor == monitor))
            .unwrap_or(0);
        Self {
            monitors,
            windows,
            target: Target::Screen,
            monitor,
            window,
            focused: window,
            pointed: false,
            region: None,
            adjusting: false,
            drag: None,
        }
    }

    pub fn target(&self) -> Target {
        self.target
    }

    pub fn has_windows(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Whether Esc would step back to the screen rather than cancel.
    pub fn stepped(&self) -> bool {
        match self.target {
            Target::Screen => false,
            Target::Window => !self.pointed,
            Target::Region => true,
        }
    }

    /// Whether a button that went down outside the guide is still held.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The monitor with what is lit (and the guide).
    pub fn lit_monitor(&self) -> usize {
        match self.target {
            Target::Screen => None,
            Target::Window => self.windows.get(self.window).map(|w| w.monitor),
            Target::Region => self.region.map(|(monitor, _)| monitor),
        }
        .unwrap_or(self.monitor)
    }

    /// What of `monitor` would be taken now.
    pub fn lit(&self, monitor: usize) -> Option<Rect> {
        if monitor != self.lit_monitor() {
            return None;
        }
        let (w, h) = self.monitors.get(monitor)?.size;
        match self.target {
            Target::Screen => Some(Rect::new(0, 0, w, h)),
            Target::Window => self.windows.get(self.window)?.rect.clipped(w, h),
            Target::Region => self.region.map(|(_, rect)| rect),
        }
    }

    fn take(&self) -> Outcome {
        let monitor = self.lit_monitor();
        match (self.target, self.lit(monitor)) {
            (Target::Screen, _) => Outcome::Take(monitor, None),
            (_, Some(rect)) => Outcome::Take(monitor, Some(rect)),
            _ => Outcome::Choosing,
        }
    }

    pub fn act(&mut self, action: Action) -> Outcome {
        match action {
            Action::Take => return self.take(),
            // The lit window, else the focused one, at once.
            Action::Window if self.has_windows() => {
                if self.target != Target::Window {
                    self.window = self.focused;
                    self.target = Target::Window;
                }
                return self.take();
            }
            Action::Window => {}
            Action::Monitor => {
                self.monitor = self.lit_monitor();
                self.target = Target::Screen;
                return self.take();
            }
            Action::Region => {
                if self.region.is_none() {
                    let monitor = self.lit_monitor();
                    let (w, h) = self.monitors[monitor].size;
                    self.region = Some((monitor, Rect::new(w / 4, h / 4, (w / 2).max(1), (h / 2).max(1))));
                }
                self.target = Target::Region;
                self.pointed = false;
                self.adjusting = true;
            }
            Action::Back => {
                self.drag = None;
                if !self.stepped() {
                    return Outcome::Cancel;
                }
                // The monitor last worked on stays the lit one.
                self.monitor = self.lit_monitor();
                self.target = Target::Screen;
                self.pointed = false;
                self.adjusting = false;
            }
        }
        Outcome::Choosing
    }

    /// A key going down. Only the motions act again while a key is held.
    pub fn key(&mut self, event: &Event, keys: &Keymap, binds: &Binds) -> Outcome {
        let Event::Key { pressed: true, repeat, .. } = event else { return Outcome::Choosing };
        if let Some((way, resize, fine)) = motion(event, keys) {
            self.motion(way, resize, if fine { FINE } else { STEP });
            return Outcome::Choosing;
        }
        if *repeat {
            return Outcome::Choosing;
        }
        if input::plain(event, Key::Escape) {
            self.act(Action::Back)
        } else if input::plain(event, Key::Enter) || input::plain(event, Key::Space) {
            self.act(Action::Take)
        } else if binds.window.pressed(event) {
            self.act(Action::Window)
        } else if binds.region.pressed(event) {
            self.act(Action::Region)
        } else if binds.monitor.pressed(event) {
            self.act(Action::Monitor)
        } else {
            Outcome::Choosing
        }
    }

    /// Moves or resizes the region; otherwise walks the windows of all monitors, and where no window lies that way, the
    /// monitors.
    fn motion(&mut self, way: Direction, resize: bool, step: i32) {
        if self.target == Target::Region {
            self.move_region(way, resize, step);
            return;
        }
        if resize {
            return;
        }
        self.pointed = false;
        let centres: Vec<_> = self.windows.iter().map(|w| centre(self.monitors[w.monitor].position, w.rect)).collect();
        if self.target == Target::Screen {
            // Start at a window of the lit monitor, and go from it at once if one lies that way.
            let on = |i: &usize| self.windows.get(*i).is_some_and(|w| w.monitor == self.monitor);
            let start = Some(self.focused).filter(on).or_else(|| (0..self.windows.len()).find(on));
            if let Some(start) = start {
                self.window = toward(&centres, start, way).unwrap_or(start);
                self.target = Target::Window;
                return;
            }
        } else if let Some(window) = toward(&centres, self.window, way) {
            self.window = window;
            return;
        }
        let monitors: Vec<_> =
            self.monitors.iter().map(|m| centre(m.position, Rect::new(0, 0, m.size.0, m.size.1))).collect();
        if let Some(monitor) = toward(&monitors, self.lit_monitor(), way) {
            self.monitor = monitor;
            self.target = Target::Screen;
        }
    }

    fn move_region(&mut self, way: Direction, resize: bool, step: i32) {
        let Some((monitor, rect)) = &mut self.region else { return };
        let bounds = self.monitors[*monitor].size;
        let (dx, dy) = way.step();
        if resize {
            // Right and down grow, left and up shrink; a region at the edge grows the other way.
            rect.w = (rect.w + dx * step).clamp(1, bounds.0);
            rect.h = (rect.h + dy * step).clamp(1, bounds.1);
        } else {
            rect.x += dx * step;
            rect.y += dy * step;
        }
        rect.x = rect.x.clamp(0, bounds.0 - rect.w);
        rect.y = rect.y.clamp(0, bounds.1 - rect.h);
    }

    /// The topmost window at a point.
    fn window_at(&self, monitor: usize, (x, y): (f64, f64)) -> Option<usize> {
        self.windows.iter().rposition(|w| w.monitor == monitor && contains(w.rect, (x, y)))
    }

    /// The pointer moved, on the monitor a held button started on. It lights the window under it, or the whole monitor
    /// where there is none; a region stays.
    pub fn pointer_moved(&mut self, monitor: usize, at: (f64, f64)) {
        if let Some(drag) = &mut self.drag {
            if drag.monitor != monitor {
                return;
            }
            drag.moved |= (at.0 - drag.from.0).abs() >= DRAG || (at.1 - drag.from.1).abs() >= DRAG;
            if !drag.moved {
                return;
            }
            let (w, h) = self.monitors[monitor].size;
            if let Some(rect) = between(drag.from, at, w, h) {
                drag.made = true;
                self.region = Some((monitor, rect));
                self.target = Target::Region;
            }
            return;
        }
        self.point(monitor, at);
    }

    fn point(&mut self, monitor: usize, at: (f64, f64)) {
        if self.target == Target::Region {
            return;
        }
        self.monitor = monitor;
        self.pointed = true;
        match self.window_at(monitor, at) {
            Some(window) => {
                self.window = window;
                self.target = Target::Window;
            }
            None => self.target = Target::Screen,
        }
    }

    /// The left button went down.
    pub fn press(&mut self, monitor: usize, at: (f64, f64)) {
        // A click without a motion before it takes what is under it too.
        self.point(monitor, at);
        self.drag = Some(Drag { monitor, from: at, moved: false, made: false });
    }

    /// The left button came up: the end of a drag, which takes its region unless it is to be adjusted (a region was
    /// asked for, or `keep`), or a click, which takes what is lit under the pointer.
    pub fn release(&mut self, at: (f64, f64), keep: bool) -> Outcome {
        let Some(drag) = self.drag.take() else { return Outcome::Choosing };
        if drag.moved {
            self.adjusting |= drag.made && keep;
            return if drag.made && !self.adjusting { self.take() } else { Outcome::Choosing };
        }
        match self.lit(drag.monitor) {
            Some(rect) if contains(rect, at) => self.take(),
            _ => Outcome::Choosing,
        }
    }
}

/// The motion a key asks for: its direction, whether it resizes (Shift) and whether it is fine (Ctrl). The arrows and
/// the keymap's motion keys.
fn motion(event: &Event, keys: &Keymap) -> Option<(Direction, bool, bool)> {
    let mut bare = event.clone();
    let Event::Key { modifiers, .. } = &mut bare else { return None };
    let (resize, fine) = (modifiers.shift, modifiers.ctrl || modifiers.command);
    if modifiers.alt {
        return None;
    }
    *modifiers = Modifiers::NONE;
    Direction::ALL
        .into_iter()
        .zip(keys.motion.iter())
        .find(|&(way, bind)| input::plain(&bare, input::arrow(way)) || bind.pressed(&bare))
        .map(|(way, _)| (way, resize, fine))
}

fn contains(r: Rect, (x, y): (f64, f64)) -> bool {
    x >= r.x as f64 && y >= r.y as f64 && x < (r.x + r.w) as f64 && y < (r.y + r.h) as f64
}

/// The middle of a rectangle of a monitor, among all monitors.
fn centre((left, top): (i32, i32), r: Rect) -> (i32, i32) {
    (left + r.x + r.w / 2, top + r.y + r.h / 2)
}

/// The nearest of `centres` lying `way` of the one at `from`; what is off to the side counts double.
fn toward(centres: &[(i32, i32)], from: usize, way: Direction) -> Option<usize> {
    let &(x, y) = centres.get(from)?;
    let (sx, sy) = way.step();
    centres
        .iter()
        .enumerate()
        .filter_map(|(i, &(cx, cy))| {
            let (dx, dy) = (cx - x, cy - y);
            let ahead = dx * sx + dy * sy;
            let aside = (dx * sy).abs() + (dy * sx).abs();
            (i != from && ahead > 0).then_some((ahead + 2 * aside, i))
        })
        .min()
        .map(|(_, i)| i)
}

/// The rectangle between two points, kept inside `w` by `h`.
fn between(from: (f64, f64), to: (f64, f64), w: i32, h: i32) -> Option<Rect> {
    let (x0, x1) = (from.0.min(to.0).floor() as i32, from.0.max(to.0).ceil() as i32);
    let (y0, y1) = (from.1.min(to.1).floor() as i32, from.1.max(to.1).ceil() as i32);
    Rect::new(x0, y0, x1 - x0, y1 - y0).clipped(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two monitors side by side; two windows on the first, one on the second.
    fn select() -> Select {
        let monitor = |x| Monitor { position: (x, 0), size: (800, 600) };
        let window = |monitor, x, focused| Window { monitor, rect: Rect::new(x, 0, 400, 600), focused };
        let windows = vec![window(0, 0, false), window(0, 400, true), window(1, 0, false)];
        Select::new(vec![monitor(0), monitor(800)], windows, 0)
    }

    fn key(key: Key, at: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(at), pressed: true, repeat: false, modifiers }
    }

    fn press(select: &mut Select, pressed: Key) -> Outcome {
        held(select, pressed, Modifiers::NONE)
    }

    fn held(select: &mut Select, pressed: Key, modifiers: Modifiers) -> Outcome {
        select.key(&key(pressed, pressed, modifiers), &Keymap::default(), &Binds::default())
    }

    #[test]
    fn the_overlay_keys_clash_with_none_of_the_desktops() {
        let binds = Binds::default();
        Keymap::default()
            .check(&[("window", &binds.window), ("region", &binds.region), ("monitor", &binds.monitor)])
            .unwrap();
    }

    #[test]
    fn enter_and_space_take_the_screen_at_first() {
        for take in [Key::Enter, Key::Space, Key::M] {
            assert_eq!(press(&mut select(), take), Outcome::Take(0, None));
        }
    }

    #[test]
    fn w_takes_the_focused_window_at_once() {
        assert_eq!(press(&mut select(), Key::W), Outcome::Take(0, Some(Rect::new(400, 0, 400, 600))));
        // Also after the pointer had lit another and was followed by the region and back.
        let mut select = select();
        select.pointer_moved(0, (10.0, 10.0));
        press(&mut select, Key::R);
        press(&mut select, Key::Escape);
        assert_eq!(press(&mut select, Key::W), Outcome::Take(0, Some(Rect::new(400, 0, 400, 600))));
    }

    #[test]
    fn the_motions_walk_the_windows_across_monitors_without_a_mode_key() {
        // Nothing lies right of the focused window on its monitor but the other monitor's window.
        let mut select = select();
        press(&mut select, Key::L);
        assert_eq!(press(&mut select, Key::Space), Outcome::Take(1, Some(Rect::new(0, 0, 400, 600))));
        press(&mut select, Key::J);
        press(&mut select, Key::ArrowLeft);
        assert_eq!(press(&mut select, Key::Enter), Outcome::Take(0, Some(Rect::new(0, 0, 400, 600))));
        press(&mut select, Key::L);
        press(&mut select, Key::L);
        assert_eq!(press(&mut select, Key::M), Outcome::Take(1, None));
    }

    #[test]
    fn without_windows_the_motions_choose_the_monitor() {
        let monitor = |x| Monitor { position: (x, 0), size: (800, 600) };
        let mut select = Select::new(vec![monitor(0), monitor(800)], Vec::new(), 0);
        press(&mut select, Key::L);
        assert_eq!(press(&mut select, Key::Enter), Outcome::Take(1, None));
        press(&mut select, Key::ArrowLeft);
        assert_eq!(press(&mut select, Key::Enter), Outcome::Take(0, None));
    }

    #[test]
    fn a_region_is_moved_resized_and_kept_inside_the_monitor() {
        let mut select = select();
        press(&mut select, Key::R);
        assert_eq!(select.lit(0), Some(Rect::new(200, 150, 400, 300)));
        press(&mut select, Key::L);
        held(&mut select, Key::ArrowDown, Modifiers::COMMAND);
        held(&mut select, Key::J, Modifiers::SHIFT);
        held(&mut select, Key::K, Modifiers::SHIFT | Modifiers::COMMAND);
        assert_eq!(select.lit(0), Some(Rect::new(220, 151, 380, 301)));
        for _ in 0..50 {
            press(&mut select, Key::L);
        }
        assert_eq!(select.lit(0), Some(Rect::new(420, 151, 380, 301)));
        // At the edge it grows the other way.
        held(&mut select, Key::L, Modifiers::SHIFT);
        assert_eq!(press(&mut select, Key::Space), Outcome::Take(0, Some(Rect::new(400, 151, 400, 301))));
        // Alt asks for nothing.
        held(&mut select, Key::I, Modifiers::ALT);
        assert_eq!(select.lit(0), Some(Rect::new(400, 151, 400, 301)));
    }

    #[test]
    fn escape_steps_back_from_what_keys_chose_then_cancels() {
        let mut select = select();
        press(&mut select, Key::R);
        press(&mut select, Key::L);
        assert_eq!(press(&mut select, Key::Escape), Outcome::Choosing);
        assert_eq!(select.target(), Target::Screen);
        // The region is where it was left.
        press(&mut select, Key::R);
        assert_eq!(select.lit(0), Some(Rect::new(220, 150, 400, 300)));
        press(&mut select, Key::Escape);
        assert_eq!(press(&mut select, Key::Escape), Outcome::Cancel);
        // A window lit by keys is a step; one the pointer rests on is not.
        press(&mut select, Key::J);
        assert_eq!(press(&mut select, Key::Escape), Outcome::Choosing);
        select.pointer_moved(0, (10.0, 10.0));
        assert_eq!(press(&mut select, Key::Escape), Outcome::Cancel);
    }

    #[test]
    fn binds_work_on_a_russian_layout_and_held_keys_only_move() {
        let mut select = select();
        // W typed Cyrillic: named by its position, as `deskkit::input::key_event` does.
        let w = input::key_event((0x6c3, Some('ц'), 17), true, false, Modifiers::NONE).unwrap();
        let taken = select.key(&w, &Keymap::default(), &Binds::default());
        assert_eq!(taken, Outcome::Take(0, Some(Rect::new(400, 0, 400, 600))));
        let repeated =
            |k| Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: true, modifiers: Modifiers::NONE };
        assert_eq!(select.key(&repeated(Key::Enter), &Keymap::default(), &Binds::default()), Outcome::Choosing);
        select.key(&repeated(Key::J), &Keymap::default(), &Binds::default());
        assert_eq!(select.lit(0), Some(Rect::new(0, 0, 400, 600)));
    }

    #[test]
    fn a_drag_takes_its_region_unless_it_is_kept() {
        let mut taken = select();
        taken.press(0, (10.0, 20.0));
        taken.pointer_moved(0, (110.0, 70.0));
        assert_eq!(taken.release((110.0, 70.0), false), Outcome::Take(0, Some(Rect::new(10, 20, 100, 50))));

        let mut kept = select();
        kept.press(0, (10.0, 20.0));
        kept.pointer_moved(0, (110.0, 70.0));
        assert_eq!(kept.release((110.0, 70.0), true), Outcome::Choosing);
        assert_eq!(kept.lit(0), Some(Rect::new(10, 20, 100, 50)));
        // A click outside it does nothing, inside takes it.
        kept.press(0, (500.0, 500.0));
        assert_eq!(kept.release((500.0, 500.0), false), Outcome::Choosing);
        // A flat drag draws nothing and does not take the old region.
        kept.press(0, (500.0, 500.0));
        kept.pointer_moved(0, (600.0, 500.0));
        assert_eq!(kept.release((600.0, 500.0), false), Outcome::Choosing);
        kept.press(0, (50.0, 40.0));
        assert_eq!(kept.release((50.0, 40.0), false), Outcome::Take(0, Some(Rect::new(10, 20, 100, 50))));
    }

    #[test]
    fn a_region_asked_for_is_taken_only_when_confirmed() {
        let drag = |select: &mut Select, from: (f64, f64), to: (f64, f64)| {
            select.press(0, from);
            select.pointer_moved(0, to);
            select.release(to, false)
        };
        let mut asked = select();
        press(&mut asked, Key::R);
        // Each drag draws it anew.
        assert_eq!(drag(&mut asked, (10.0, 20.0), (110.0, 70.0)), Outcome::Choosing);
        assert_eq!(drag(&mut asked, (30.0, 40.0), (230.0, 140.0)), Outcome::Choosing);
        assert_eq!(press(&mut asked, Key::Enter), Outcome::Take(0, Some(Rect::new(30, 40, 200, 100))));
        asked.press(0, (50.0, 60.0));
        assert_eq!(asked.release((50.0, 60.0), false), Outcome::Take(0, Some(Rect::new(30, 40, 200, 100))));
        // Back on the screen a drag takes at once again.
        press(&mut asked, Key::Escape);
        assert_eq!(drag(&mut asked, (10.0, 20.0), (110.0, 70.0)), Outcome::Take(0, Some(Rect::new(10, 20, 100, 50))));

        // A drag kept with Shift is being adjusted too.
        let mut kept = select();
        kept.press(0, (10.0, 20.0));
        kept.pointer_moved(0, (110.0, 70.0));
        assert_eq!(kept.release((110.0, 70.0), true), Outcome::Choosing);
        assert_eq!(drag(&mut kept, (30.0, 40.0), (230.0, 140.0)), Outcome::Choosing);
    }

    #[test]
    fn the_pointer_lights_the_window_under_it_else_the_screen() {
        let mut windows = select();
        windows.pointer_moved(0, (10.0, 10.0));
        assert_eq!(windows.lit(0), Some(Rect::new(0, 0, 400, 600)));
        // A click, also without a motion first.
        windows.press(0, (500.0, 10.0));
        assert_eq!(windows.release((500.0, 10.0), false), Outcome::Take(0, Some(Rect::new(400, 0, 400, 600))));
        // Beside the windows: the monitor.
        windows.pointer_moved(1, (600.0, 10.0));
        windows.press(1, (600.0, 10.0));
        assert_eq!(windows.release((600.0, 10.0), false), Outcome::Take(1, None));
    }

    #[test]
    fn without_windows_there_is_no_window_to_take() {
        let mut select = Select::new(vec![Monitor { position: (0, 0), size: (800, 600) }], Vec::new(), 0);
        assert_eq!(press(&mut select, Key::W), Outcome::Choosing);
        assert_eq!(select.target(), Target::Screen);
        assert_eq!(press(&mut select, Key::Enter), Outcome::Take(0, None));
    }
}
