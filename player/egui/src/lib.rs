//! mpdgrid's view of the player (egui + deskkit), for its own window (`main.rs`) and for a program that shows the player
//! inside itself, as the hub does. See `CLAUDE.md` and `docs/` for how it fits together.

mod app;
mod covers;
mod input;
mod pages;
mod playbar;

// The toolkit-neutral half, under the names the modules here use.
pub use mpdgrid_core::{backend, cli, config, library, player, state, view};

/// One player: give it every frame's `Ui` with `Player::frame`.
pub use app::App as Player;
