//! The file manager without a UI: one directory as a list, labels and label ranges, marks, the input line and its
//! verbs, and the file operations. A frontend shows a [`session::Session`], feeds it the input line and carries out
//! the [`session::Effect`]s it asks for.

pub mod config;
pub mod filter;
pub mod key;
pub mod label;
pub mod line;
pub mod listing;
pub mod ops;
pub mod session;
pub mod template;
pub mod verb;
