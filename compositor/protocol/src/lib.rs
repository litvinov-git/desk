//! The messages the compositor and its tools exchange over a socket: one JSON
//! value per line. The messages are plain data that both ends (and tests)
//! share; [`client`] is the blocking client the tools ask with.
//!
//! A client sends a [`Request`] and gets a [`Reply`] with the same `id`. After
//! `subscribe` it also receives [`Event`]s, which carry no `id`. Unknown
//! fields are ignored, so either side may grow without breaking the other.

mod card;
pub mod client;
mod command;
mod event;
mod grant;
mod line;
mod prompt;
mod reply;
mod types;

pub use card::{card_message, card_socket};
pub use command::{Action, Button, Command, Direction, Request};
pub use event::{Event, EventKind, Switch};
pub use grant::{Geometry, GrantInfo, Ring, Scope, WindowInfo};
pub use line::{Line, Lines, MAX_LINE};
pub use prompt::{PROMPT_GRANTED, PromptProcess, PromptRequest};
pub use reply::{Error, ErrorCode, Outcome, Reply, parse_request};
pub use types::{Focused, Hello, Mode, Monitor, WindowArea, Workspace};

/// Bumped when a message changes in a way older clients cannot ignore.
pub const VERSION: u32 = 1;

/// A message as one line, newline included.
pub fn encode<T: serde::Serialize>(message: &T) -> Vec<u8> {
    // These types are plain data with string keys: they always serialize.
    let mut line = serde_json::to_vec(message).expect("protocol messages serialize");
    line.push(b'\n');
    line
}
