//! How the app is laid out: the view (split or one page at a time), which page has the focus, and the moves
//! the keys make.

use serde::{Deserialize, Serialize};

/// Whether Now playing and the albums share the window or take it one at a time. Saved between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// Now playing takes the left half of a wide window, the top half of a tall one; the albums take the rest.
    Split,
    /// One page fills the window: the one with the focus.
    Single,
}

impl View {
    /// The other view.
    pub fn toggled(self) -> View {
        match self {
            View::Split => View::Single,
            View::Single => View::Split,
        }
    }
}

/// The page the keys act on (and, in the single view, the page shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Albums,
    NowPlaying,
}

impl Focus {
    /// The other page.
    pub fn toggled(self) -> Focus {
        match self {
            Focus::Albums => Focus::NowPlaying,
            Focus::NowPlaying => Focus::Albums,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_flip_back() {
        assert_eq!(View::Split.toggled().toggled(), View::Split);
        assert_eq!(Focus::Albums.toggled(), Focus::NowPlaying);
    }
}
