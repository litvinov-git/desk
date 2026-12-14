//! The socket: one request, one reply.

use std::path::PathBuf;

use protocol::{Command, Outcome, client::Client};
use serde_json::{Map, Value};

/// A refusal or failure, as the compositor or this program put it.
pub struct Failure {
    pub code: String,
    pub msg: String,
}

pub struct Conn {
    client: Client,
}

/// `$COMPOSITOR_SOCKET`, which everything the compositor starts has, or the
/// socket named after `$WAYLAND_DISPLAY`.
pub fn socket_path() -> Result<PathBuf, String> {
    if let Some(path) = protocol::client::socket() {
        return Ok(path);
    }
    let dir =
        std::env::var_os("XDG_RUNTIME_DIR").ok_or("no COMPOSITOR_SOCKET and no XDG_RUNTIME_DIR")?;
    let display = std::env::var("WAYLAND_DISPLAY")
        .map_err(|_| "no COMPOSITOR_SOCKET and no WAYLAND_DISPLAY")?;
    Ok(PathBuf::from(dir).join(format!("compositor-{display}.sock")))
}

impl Conn {
    pub fn open() -> Result<Conn, String> {
        let path = socket_path()?;
        let client = Client::connect(&path, None)
            .map_err(|e| format!("cannot reach {}: {e}", path.display()))?;
        Ok(Conn { client })
    }

    /// Sends a command and waits for its reply.
    pub fn call(&mut self, command: Command) -> Result<Value, Failure> {
        answer(self.client.call(command))
    }

    /// `call` with a request given as its fields, for `raw`.
    pub fn call_fields(&mut self, fields: Map<String, Value>) -> Result<Value, Failure> {
        answer(self.client.call_fields(fields))
    }
}

fn answer(outcome: std::io::Result<Outcome>) -> Result<Value, Failure> {
    match outcome {
        Ok(Outcome::Ok(value)) => Ok(value),
        Ok(Outcome::Err(err)) => Err(Failure {
            // The code as it is written on the wire.
            code: serde_json::to_value(err.code)
                .ok()
                .and_then(|code| code.as_str().map(str::to_string))
                .unwrap_or_else(|| "?".into()),
            msg: err.msg,
        }),
        Err(err) => Err(Failure {
            code: "io".into(),
            msg: err.to_string(),
        }),
    }
}
