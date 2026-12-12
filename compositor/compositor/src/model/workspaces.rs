//! The fixed set of named workspaces and which monitor shows which of them.
//! Invariant: every monitor shows exactly one workspace, and no workspace is
//! shown twice.

use smithay::utils::Point;

use super::layout::{Mode, Rect, Tree};

#[derive(Debug)]
pub struct Workspace<W> {
    pub name: &'static str,
    pub mode: Mode,
    pub tree: Tree<W>,
    /// Dialogs, drawn centered above the tree.
    pub floating: Vec<W>,
    /// Most recently focused last.
    focus_stack: Vec<W>,
    /// Window that asked for fullscreen, and the mode to return to.
    fullscreen: Option<(W, Mode)>,
}

impl<W: Clone + PartialEq> Workspace<W> {
    fn new(name: &'static str, mode: Mode) -> Self {
        Self {
            name,
            mode,
            tree: Tree::default(),
            floating: Vec::new(),
            focus_stack: Vec::new(),
            fullscreen: None,
        }
    }

    /// An application's fullscreen request switches the workspace to monocle.
    pub fn set_fullscreen(&mut self, window: &W) {
        let restore = self.fullscreen.take().map_or(self.mode, |(_, mode)| mode);
        self.fullscreen = Some((window.clone(), restore));
        self.mode = Mode::Monocle;
        self.focus(window);
    }

    pub fn unset_fullscreen(&mut self, window: &W) {
        if self.fullscreen_window() == Some(window)
            && let Some((_, mode)) = self.fullscreen.take()
        {
            self.mode = mode;
        }
    }

    pub fn fullscreen_window(&self) -> Option<&W> {
        self.fullscreen.as_ref().map(|(w, _)| w)
    }

    pub fn toggle_monocle(&mut self) {
        self.fullscreen = None;
        self.mode = match self.mode {
            Mode::Dwindle => Mode::Monocle,
            Mode::Monocle => Mode::Dwindle,
        };
    }

    pub fn add(&mut self, window: W, floating: bool) {
        if floating {
            self.floating.push(window.clone());
        } else {
            let target = self
                .focus_stack
                .iter()
                .rev()
                .find(|w| self.tree.contains(w))
                .cloned();
            self.tree.insert(window.clone(), target.as_ref());
        }
        self.focus_stack.push(window);
    }

    /// The tile `window` would get if it were added now, and the number of
    /// tiles there would be.
    pub fn preview(&self, window: W, area: Rect) -> (Rect, usize) {
        let mut tree = self.tree.clone();
        let target = self.focused_tiled();
        tree.insert(window.clone(), target.as_ref());
        let tiles = tree.arrange(area);
        let count = tiles.len();
        let tile = tiles.into_iter().find(|(w, _)| *w == window);
        (tile.map_or(area, |(_, rect)| rect), count)
    }

    pub fn remove(&mut self, window: &W) {
        self.unset_fullscreen(window);
        self.tree.remove(window);
        self.floating.retain(|w| w != window);
        self.focus_stack.retain(|w| w != window);
    }

    /// Removes a window that goes away from view. If it had focus, focus goes
    /// to whatever takes its place in the layout; a floating window hands it
    /// back to the one focused before.
    pub fn close(&mut self, window: &W, area: Rect) {
        let had_focus = self.focused() == Some(window);
        let hole = self
            .tree
            .arrange(area)
            .into_iter()
            .find(|(w, _)| w == window);
        self.remove(window);
        if had_focus && let Some((_, hole)) = hole {
            let center = hole.loc + Point::from((hole.size.w / 2, hole.size.h / 2));
            let mut tiles = self.tree.arrange(area).into_iter();
            if let Some((next, _)) = tiles.find(|(_, rect)| rect.contains(center)) {
                self.focus(&next);
            }
        }
    }

    pub fn contains(&self, window: &W) -> bool {
        self.focus_stack.contains(window)
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.focus_stack.iter()
    }

    pub fn focused(&self) -> Option<&W> {
        self.focus_stack.last()
    }

    /// The tiled window that was focused last, shown in monocle mode.
    pub fn focused_tiled(&self) -> Option<W> {
        self.focus_stack
            .iter()
            .rev()
            .find(|w| !self.floating.contains(w))
            .cloned()
    }

    pub fn focus(&mut self, window: &W) {
        if let Some(i) = self.focus_stack.iter().position(|w| w == window) {
            let w = self.focus_stack.remove(i);
            self.focus_stack.push(w);
        }
    }
}

#[derive(Debug)]
pub struct Workspaces<W> {
    pub list: Vec<Workspace<W>>,
    /// Index into `list` for every monitor, in monitor order.
    pub shown: Vec<usize>,
    /// Index into `shown`.
    pub active: usize,
    /// Shown by the next monitor while there is none.
    fallback: usize,
}

impl<W: Clone + PartialEq> Workspaces<W> {
    pub fn new(config: impl IntoIterator<Item = (&'static str, Mode)>) -> Self {
        Self {
            list: config
                .into_iter()
                .map(|(name, mode)| Workspace::new(name, mode))
                .collect(),
            shown: Vec::new(),
            active: 0,
            fallback: 0,
        }
    }

    /// The workspace of the focused monitor, or the one the next monitor will
    /// show.
    pub fn current(&self) -> usize {
        self.shown
            .get(self.active)
            .copied()
            .unwrap_or(self.fallback)
    }

    pub fn current_mut(&mut self) -> &mut Workspace<W> {
        let i = self.current();
        &mut self.list[i]
    }

    /// The first monitor shows what was current without one. Further ones show
    /// `preferred` if no other does, else the first hidden workspace.
    pub fn add_monitor(&mut self, preferred: Option<usize>) {
        if self.shown.is_empty() {
            self.shown.push(self.fallback);
            return;
        }
        let hidden = preferred
            .into_iter()
            .chain(0..self.list.len())
            .find(|i| !self.shown.contains(i))
            .expect("more monitors than workspaces");
        self.shown.push(hidden);
    }

    /// Returns the workspace the monitor was showing. If the monitor had focus,
    /// that workspace stays in view on the monitor that gets it.
    pub fn remove_monitor(&mut self, monitor: usize) -> usize {
        let focused = self.active == monitor;
        let shown = self.shown.remove(monitor);
        if self.active > monitor || self.active >= self.shown.len() {
            self.active = self.active.saturating_sub(1);
        }
        if focused {
            match self.shown.get_mut(self.active) {
                Some(next) => *next = shown,
                None => self.fallback = shown,
            }
        }
        shown
    }

    /// The monitor showing a workspace.
    pub fn monitor_of(&self, workspace: usize) -> Option<usize> {
        self.shown.iter().position(|&w| w == workspace)
    }

    /// Shows a workspace on the focused monitor. If another monitor has it, the
    /// two monitors swap workspaces.
    pub fn show(&mut self, workspace: usize) {
        if self.shown.is_empty() {
            self.fallback = workspace;
            return;
        }
        let previous = self.current();
        if let Some(other) = self.monitor_of(workspace) {
            self.shown[other] = previous;
        }
        self.shown[self.active] = workspace;
    }

    /// The workspace holding a window.
    pub fn find(&self, window: &W) -> Option<usize> {
        self.list.iter().position(|ws| ws.contains(window))
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.list.iter().flat_map(|ws| ws.windows())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spaces() -> Workspaces<u32> {
        Workspaces::new([
            ("A", Mode::Dwindle),
            ("S", Mode::Dwindle),
            ("D", Mode::Monocle),
        ])
    }

    #[test]
    fn monitors_start_with_the_first_hidden_workspace() {
        let mut ws = spaces();
        ws.add_monitor(None);
        ws.add_monitor(None);
        assert_eq!(ws.shown, vec![0, 1]);
    }

    #[test]
    fn a_returning_monitor_gets_its_workspace_back() {
        let mut ws = spaces();
        ws.add_monitor(None);
        ws.show(2);
        let shown = ws.remove_monitor(0);
        ws.add_monitor(Some(shown));
        assert_eq!(ws.shown, vec![2]);
        ws.add_monitor(Some(2));
        assert_eq!(ws.shown, vec![2, 0]);
    }

    #[test]
    fn closing_focuses_what_takes_the_place() {
        let area = Rect::new((0, 0).into(), (1000, 600).into());
        let mut ws = spaces();
        let one = ws.current_mut();
        // 1 on the left; 2 above 3 on the right.
        for window in [1, 2, 3] {
            one.add(window, false);
            one.tree.arrange(area);
        }
        one.focus(&1);
        one.focus(&2);
        one.close(&2, area);
        assert_eq!(one.focused(), Some(&3));
    }

    #[test]
    fn the_workspace_in_view_survives_its_monitor() {
        let mut ws = spaces();
        ws.add_monitor(None);
        ws.add_monitor(None);
        ws.remove_monitor(0);
        assert_eq!(ws.shown, vec![0]);
        ws.show(2);
        ws.remove_monitor(0);
        assert_eq!(ws.current(), 2);
        ws.add_monitor(Some(1));
        assert_eq!(ws.shown, vec![2]);
    }

    #[test]
    fn showing_a_visible_workspace_swaps_monitors() {
        let mut ws = spaces();
        ws.add_monitor(None);
        ws.add_monitor(None);
        ws.show(1);
        assert_eq!(ws.shown, vec![1, 0]);
        ws.show(2);
        assert_eq!(ws.shown, vec![2, 0]);
    }

    #[test]
    fn removing_a_monitor_keeps_focus_valid() {
        let mut ws = spaces();
        ws.add_monitor(None);
        ws.add_monitor(None);
        ws.active = 1;
        ws.remove_monitor(0);
        assert_eq!((ws.active, ws.current()), (0, 1));
        ws.remove_monitor(0);
        // Without monitors the last workspace in view stays current.
        assert_eq!((ws.active, ws.current()), (0, 1));
    }

    #[test]
    fn fullscreen_restores_the_previous_mode() {
        let mut ws = spaces();
        let a = ws.current_mut();
        a.add(1, false);
        a.set_fullscreen(&1);
        a.set_fullscreen(&1);
        assert_eq!(a.mode, Mode::Monocle);
        a.remove(&1);
        assert_eq!(a.mode, Mode::Dwindle);
    }

    #[test]
    fn focus_falls_back_to_the_previous_window() {
        let mut ws = spaces();
        let a = ws.current_mut();
        a.add(1, false);
        a.add(2, false);
        a.add(3, true);
        a.focus(&1);
        a.remove(&1);
        assert_eq!(a.focused(), Some(&3));
        assert_eq!(a.focused_tiled(), Some(2));
    }
}
