//! Window management: what is where, and what has focus.

pub mod api;
pub mod arrange;
pub mod outputs;

mod actions;
mod focus;
mod hub;
mod spawn;
mod windows;

pub use windows::{app_id, is_mapped};
