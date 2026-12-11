//! The highlight model of `deskkit`, for this app: a page's options are asked for a `Target`.

pub use deskkit::prompt::{INVERT, Out};
use mpdgrid_core::options::Target;

/// What both pages hold: the search, the sort list and the highlight.
pub type Prompt = deskkit::prompt::Prompt<Target>;
