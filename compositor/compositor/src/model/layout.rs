//! Window arrangement of a single workspace: a dwindle tree plus a monocle mode.
//! Generic over the window handle so it can be tested without Wayland.

use smithay::utils::{Logical, Rectangle};

pub type Rect = Rectangle<i32, Logical>;

const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dwindle,
    Monocle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Children side by side.
    X,
    /// Children stacked.
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub fn axis(self) -> Axis {
        match self {
            Direction::Left | Direction::Right => Axis::X,
            Direction::Up | Direction::Down => Axis::Y,
        }
    }

    pub fn is_forward(self) -> bool {
        matches!(self, Direction::Right | Direction::Down)
    }
}

#[derive(Debug, Clone)]
enum Node<W> {
    Leaf(W),
    Split {
        /// Chosen on the first arrange from the shape of the area, then preserved.
        axis: Option<Axis>,
        ratio: f64,
        first: Box<Node<W>>,
        second: Box<Node<W>>,
    },
}

#[derive(Debug, Clone)]
pub struct Tree<W> {
    root: Option<Node<W>>,
}

impl<W> Default for Tree<W> {
    fn default() -> Self {
        Self { root: None }
    }
}

impl<W: Clone + PartialEq> Tree<W> {
    pub fn windows(&self) -> Vec<W> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            collect(root, &mut out);
        }
        out
    }

    pub fn contains(&self, window: &W) -> bool {
        self.windows().contains(window)
    }

    /// Splits the leaf holding `target` (or the last leaf) and puts `window` second.
    pub fn insert(&mut self, window: W, target: Option<&W>) {
        let Some(root) = self.root.take() else {
            self.root = Some(Node::Leaf(window));
            return;
        };
        let target = match target {
            Some(t) if contains(&root, t) => t.clone(),
            _ => last(&root).clone(),
        };
        self.root = Some(split(root, &target, window));
    }

    pub fn remove(&mut self, window: &W) {
        self.root = self.root.take().and_then(|root| remove(root, window));
    }

    pub fn swap(&mut self, a: &W, b: &W) {
        if let Some(root) = &mut self.root {
            swap(root, a, b);
        }
    }

    /// Turns the split a window is directly part of from side by side to one
    /// above the other, or back. Takes effect once arranged.
    pub fn toggle_split(&mut self, window: &W) {
        if let Some(root) = &mut self.root {
            toggle_split(root, window);
        }
    }

    pub fn arrange(&mut self, area: Rect) -> Vec<(W, Rect)> {
        let mut out = Vec::new();
        if let Some(root) = &mut self.root {
            arrange(root, area, &mut out);
        }
        out
    }

    /// Moves the divider nearest to `window` along `axis` by `delta` pixels.
    /// `area` is the area the whole tree is arranged in.
    pub fn resize(&mut self, window: &W, axis: Axis, delta: i32, area: Rect) {
        if let Some(root) = &mut self.root {
            resize(root, window, axis, delta, area);
        }
    }
}

fn collect<W: Clone>(node: &Node<W>, out: &mut Vec<W>) {
    match node {
        Node::Leaf(w) => out.push(w.clone()),
        Node::Split { first, second, .. } => {
            collect(first, out);
            collect(second, out);
        }
    }
}

fn contains<W: PartialEq>(node: &Node<W>, window: &W) -> bool {
    match node {
        Node::Leaf(w) => w == window,
        Node::Split { first, second, .. } => contains(first, window) || contains(second, window),
    }
}

fn last<W>(node: &Node<W>) -> &W {
    match node {
        Node::Leaf(w) => w,
        Node::Split { second, .. } => last(second),
    }
}

fn split<W: PartialEq>(node: Node<W>, target: &W, new: W) -> Node<W> {
    match node {
        Node::Leaf(w) if w == *target => Node::Split {
            axis: None,
            ratio: 0.5,
            first: Box::new(Node::Leaf(w)),
            second: Box::new(Node::Leaf(new)),
        },
        Node::Split {
            axis,
            ratio,
            mut first,
            mut second,
        } => {
            if contains(&first, target) {
                first = Box::new(split(*first, target, new));
            } else {
                second = Box::new(split(*second, target, new));
            }
            Node::Split {
                axis,
                ratio,
                first,
                second,
            }
        }
        leaf => leaf,
    }
}

fn remove<W: PartialEq>(node: Node<W>, window: &W) -> Option<Node<W>> {
    match node {
        Node::Leaf(w) => (w != *window).then_some(Node::Leaf(w)),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => match (remove(*first, window), remove(*second, window)) {
            (Some(first), Some(second)) => Some(Node::Split {
                axis,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (only, None) | (None, only) => only,
        },
    }
}

fn swap<W: Clone + PartialEq>(node: &mut Node<W>, a: &W, b: &W) {
    match node {
        Node::Leaf(w) if w == a => *w = b.clone(),
        Node::Leaf(w) if w == b => *w = a.clone(),
        Node::Leaf(_) => {}
        Node::Split { first, second, .. } => {
            swap(first, a, b);
            swap(second, a, b);
        }
    }
}

fn toggle_split<W: PartialEq>(node: &mut Node<W>, window: &W) {
    let Node::Split {
        axis,
        first,
        second,
        ..
    } = node
    else {
        return;
    };
    let is_window = |node: &Node<W>| matches!(node, Node::Leaf(w) if w == window);
    if is_window(first) || is_window(second) {
        // A split that was never arranged has no orientation to turn yet.
        *axis = axis.map(|axis| match axis {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        });
    } else {
        toggle_split(first, window);
        toggle_split(second, window);
    }
}

fn divide(area: Rect, axis: Axis, ratio: f64) -> (Rect, Rect) {
    let (mut a, mut b) = (area, area);
    match axis {
        Axis::X => {
            a.size.w = (area.size.w as f64 * ratio).round() as i32;
            b.size.w = area.size.w - a.size.w;
            b.loc.x += a.size.w;
        }
        Axis::Y => {
            a.size.h = (area.size.h as f64 * ratio).round() as i32;
            b.size.h = area.size.h - a.size.h;
            b.loc.y += a.size.h;
        }
    }
    (a, b)
}

fn natural_axis(area: Rect) -> Axis {
    if area.size.w >= area.size.h {
        Axis::X
    } else {
        Axis::Y
    }
}

fn arrange<W: Clone>(node: &mut Node<W>, area: Rect, out: &mut Vec<(W, Rect)>) {
    match node {
        Node::Leaf(w) => out.push((w.clone(), area)),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let axis = *axis.get_or_insert_with(|| natural_axis(area));
            let (a, b) = divide(area, axis, *ratio);
            arrange(first, a, out);
            arrange(second, b, out);
        }
    }
}

/// Returns true once a divider has been moved.
fn resize<W: PartialEq>(
    node: &mut Node<W>,
    window: &W,
    wanted: Axis,
    delta: i32,
    area: Rect,
) -> bool {
    let Node::Split {
        axis,
        ratio,
        first,
        second,
    } = node
    else {
        return false;
    };
    let axis = axis.unwrap_or_else(|| natural_axis(area));
    let (a, b) = divide(area, axis, *ratio);
    let (child, child_area) = if contains(first, window) {
        (first, a)
    } else if contains(second, window) {
        (second, b)
    } else {
        return false;
    };
    if resize(child, window, wanted, delta, child_area) {
        return true;
    }
    if axis != wanted {
        return false;
    }
    let extent = match axis {
        Axis::X => area.size.w,
        Axis::Y => area.size.h,
    };
    *ratio = (*ratio + delta as f64 / extent.max(1) as f64).clamp(MIN_RATIO, MAX_RATIO);
    true
}

/// The window in `direction` from `from`: it must overlap on the other axis;
/// the closest one wins.
pub fn neighbor<W: Clone + PartialEq>(
    rects: &[(W, Rect)],
    from: &W,
    direction: Direction,
) -> Option<W> {
    let origin = rects.iter().find(|(w, _)| w == from)?.1;
    let span = |r: Rect, axis: Axis| match axis {
        Axis::X => (r.loc.x, r.loc.x + r.size.w),
        Axis::Y => (r.loc.y, r.loc.y + r.size.h),
    };
    let axis = direction.axis();
    let cross = if axis == Axis::X { Axis::Y } else { Axis::X };
    let (start, end) = span(origin, axis);
    let (cross_start, cross_end) = span(origin, cross);

    rects
        .iter()
        .filter(|(w, _)| w != from)
        .filter_map(|(w, r)| {
            let (s, e) = span(*r, axis);
            let (cs, ce) = span(*r, cross);
            let distance = if direction.is_forward() {
                s - end
            } else {
                start - e
            };
            let overlap = ce.min(cross_end) - cs.max(cross_start);
            (distance >= 0 && overlap > 0).then_some((w, distance, cs))
        })
        .min_by_key(|&(_, distance, cs)| (distance, cs))
        .map(|(w, ..)| w.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new((x, y).into(), (w, h).into())
    }

    const AREA: (i32, i32, i32, i32) = (0, 0, 1000, 600);

    fn area() -> Rect {
        rect(AREA.0, AREA.1, AREA.2, AREA.3)
    }

    fn three() -> Tree<u32> {
        let mut tree = Tree::default();
        tree.insert(1, None);
        tree.insert(2, Some(&1));
        tree.arrange(area());
        tree.insert(3, Some(&2));
        tree
    }

    #[test]
    fn dwindles() {
        assert_eq!(
            three().arrange(area()),
            vec![
                (1, rect(0, 0, 500, 600)),
                (2, rect(500, 0, 500, 300)),
                (3, rect(500, 300, 500, 300)),
            ]
        );
    }

    #[test]
    fn removal_gives_space_to_sibling_and_keeps_splits() {
        let mut tree = three();
        tree.arrange(area());
        tree.remove(&1);
        // 2 and 3 stay stacked although the area is now wide.
        assert_eq!(
            tree.arrange(area()),
            vec![(2, rect(0, 0, 1000, 300)), (3, rect(0, 300, 1000, 300))]
        );
        tree.remove(&2);
        tree.remove(&3);
        assert!(tree.windows().is_empty());
    }

    #[test]
    fn swaps() {
        let mut tree = three();
        tree.swap(&1, &3);
        assert_eq!(tree.windows(), vec![3, 2, 1]);
    }

    #[test]
    fn resizes_nearest_divider_on_axis() {
        let mut tree = three();
        tree.arrange(area());
        tree.resize(&3, Axis::X, 100, area());
        tree.resize(&3, Axis::Y, -60, area());
        assert_eq!(
            tree.arrange(area()),
            vec![
                (1, rect(0, 0, 600, 600)),
                (2, rect(600, 0, 400, 240)),
                (3, rect(600, 240, 400, 360)),
            ]
        );
    }

    #[test]
    fn finds_neighbors() {
        let rects = three().arrange(area());
        assert_eq!(neighbor(&rects, &1, Direction::Right), Some(2));
        assert_eq!(neighbor(&rects, &3, Direction::Left), Some(1));
        assert_eq!(neighbor(&rects, &2, Direction::Down), Some(3));
        assert_eq!(neighbor(&rects, &1, Direction::Left), None);
    }

    #[test]
    fn toggling_turns_only_the_windows_own_split() {
        let area = Rect::new((0, 0).into(), (1000, 600).into());
        let mut tree = Tree::default();
        for (window, target) in [(1, None), (2, Some(1)), (3, Some(2))] {
            tree.insert(window, target.as_ref());
            tree.arrange(area);
        }
        let before = tree.arrange(area);
        tree.toggle_split(&3);
        let after = tree.arrange(area);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[1].1.size, (250, 600).into());
        assert_eq!(after[2].1.loc, (750, 0).into());
        tree.toggle_split(&3);
        assert_eq!(tree.arrange(area), before);
    }
}
