//! mpdgrid without a toolkit: the player backend and what it publishes, the library, the config and saved state, the
//! covers loader and the desktop media controls. A UI crate (`egui`, `gpui`) draws it and turns its input into
//! `Cmd`s; it brings its own types for textures, keys and colours.

pub mod backend;
pub mod cli;
pub mod config;
pub mod covers;
pub mod library;
pub mod mpris;
pub mod options;
pub mod player;
pub mod state;
pub mod view;
