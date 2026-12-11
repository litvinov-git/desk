//! The part of `deskkit` that needs no toolkit: configured keys as plain data (`keys`), directions (`nav`), which region
//! has the focus (`focus`) and fuzzy search (`search`) and small text helpers (`text`). The apps' cores use it for their config; `deskkit` matches
//! the keys against egui's events and draws.

pub mod focus;
pub mod keys;
pub mod nav;
pub mod search;
pub mod text;
