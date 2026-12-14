//! The user's password: typing it in ([`Entry`]) and checking it with PAM ([`check`]).
//!
//! Security code, kept small on purpose. It draws nothing, knows nothing of Wayland, and decides nothing about what a
//! correct password allows: the lock screen unlocks, the compositor grants.

mod entry;
mod pam;

pub use entry::Entry;
pub use pam::check;

/// `check` on a thread of its own, off the caller's event loop as PAM stalls on a wrong password; `done` gets its
/// verdict. An error means no thread was started and nothing will come.
pub fn check_aside(
    password: zeroize::Zeroizing<String>,
    done: impl FnOnce(Result<(), String>) + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new().name("pam".into()).spawn(move || done(check(&password))).map(drop)
}
