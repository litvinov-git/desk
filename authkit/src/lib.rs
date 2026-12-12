//! The user's password: typing it in ([`Entry`]) and checking it with PAM ([`check`]).
//!
//! Security code, kept small on purpose. It draws nothing, knows nothing of Wayland, and decides nothing about what a
//! correct password allows: the lock screen unlocks, the compositor grants.

mod entry;
mod pam;

pub use entry::Entry;
pub use pam::check;
