use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::command::{Command, Request};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// Not JSON, or not a request with a numeric `id` and a `cmd`.
    BadJson,
    UnknownCommand,
    /// A known command with missing or wrong arguments.
    BadArguments,
    TooLong,
    UnsupportedVersion,
    /// A monitor or workspace of that name does not exist.
    NotFound,
    /// The connection has no grant, or not the scope the command needs.
    Denied,
    /// The compositor could not do it.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub code: ErrorCode,
    pub msg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok(Value),
    Err(Error),
}

/// `{"id":1,"ok":…}` or `{"id":1,"err":{"code":…,"msg":…}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl Reply {
    pub fn ok<T: Serialize>(id: u64, value: &T) -> Self {
        let value = serde_json::to_value(value).expect("protocol messages serialize");
        Self {
            id,
            outcome: Outcome::Ok(value),
        }
    }

    /// Success without a value.
    pub fn done(id: u64) -> Self {
        Self {
            id,
            outcome: Outcome::Ok(Value::Null),
        }
    }

    pub fn err(id: u64, code: ErrorCode, msg: impl Into<String>) -> Self {
        Self {
            id,
            outcome: Outcome::Err(Error {
                code,
                msg: msg.into(),
            }),
        }
    }
}

/// Reads one request. A request that cannot be understood comes back as the
/// reply to send instead, with the request's `id` when it had one (else 0).
pub fn parse_request(line: &[u8]) -> Result<Request, Reply> {
    let value: Value = serde_json::from_slice(line)
        .map_err(|e| Reply::err(0, ErrorCode::BadJson, e.to_string()))?;
    let id = value.get("id").and_then(Value::as_u64);
    let Some(id) = id else {
        return Err(Reply::err(0, ErrorCode::BadJson, "no numeric \"id\""));
    };
    let Some(name) = value.get("cmd").and_then(Value::as_str) else {
        return Err(Reply::err(id, ErrorCode::BadJson, "no \"cmd\""));
    };
    if !Command::NAMES.contains(&name) {
        let msg = format!("unknown command \"{}\"", name.escape_debug());
        return Err(Reply::err(id, ErrorCode::UnknownCommand, msg));
    }
    serde_json::from_value(value)
        .map_err(|e| Reply::err(id, ErrorCode::BadArguments, e.to_string()))
}
