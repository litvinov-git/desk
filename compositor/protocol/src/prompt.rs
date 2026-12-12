//! What the compositor tells the grant prompt it starts (`desk-prompt`), as
//! its one argument in JSON, and what the prompt answers.

use serde::{Deserialize, Serialize};

use crate::Scope;

/// The line the prompt writes to its standard output once the password was
/// right. Anything else, or the end of the output without it, is a refusal.
pub const PROMPT_GRANTED: &str = "granted";

/// A process as the kernel describes it, except for `args`, which a process
/// can change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptProcess {
    pub pid: u32,
    pub exe: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptRequest {
    /// Who sent the request.
    pub asker: PromptProcess,
    /// Who would get the grant.
    pub subject: PromptProcess,
    /// What the asker says the subject will run; may be empty.
    pub command: Vec<String>,
    pub scopes: Vec<Scope>,
    /// Seconds; none is until the process exits.
    pub ttl: Option<u64>,
    pub descendants: bool,
}
