//! What a motion key asks for: a direction, or Enter. Shared by every list, grid and focus change.

/// Which way a motion goes: the arrows and the configured motion keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Left,
    Down,
    Right,
}

impl Direction {
    /// All four, in the order of a keymap's `motion` list.
    pub const ALL: [Direction; 4] = [Direction::Up, Direction::Left, Direction::Down, Direction::Right];

    /// The move as (columns, rows).
    pub fn step(self) -> (i32, i32) {
        match self {
            Direction::Up => (0, -1),
            Direction::Left => (-1, 0),
            Direction::Down => (0, 1),
            Direction::Right => (1, 0),
        }
    }

    /// Leads towards the first of two regions (left of a wide window, top of a tall one), not the second.
    pub fn is_backward(self) -> bool {
        matches!(self, Direction::Up | Direction::Left)
    }
}

/// What the keyboard asks of a list: a move of the highlight, or Enter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Move(Direction),
    Enter,
}
