//! The socket: one request, one reply.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
};

use serde_json::{Value, json};

/// A refusal or failure, as the compositor or this program put it.
pub struct Failure {
    pub code: String,
    pub msg: String,
}

pub struct Conn {
    reader: BufReader<UnixStream>,
    next: u64,
}

/// `$COMPOSITOR_SOCKET`, which everything the compositor starts has, or the
/// socket named after `$WAYLAND_DISPLAY`.
pub fn socket_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("COMPOSITOR_SOCKET") {
        return Ok(path.into());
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
        let stream = UnixStream::connect(&path)
            .map_err(|e| format!("cannot reach {}: {e}", path.display()))?;
        Ok(Conn {
            reader: BufReader::new(stream),
            next: 0,
        })
    }

    /// Sends a command, given as its fields, and waits for its reply.
    pub fn call(&mut self, cmd: &str, fields: Value) -> Result<Value, Failure> {
        let fail = |msg: String| Failure {
            code: "io".into(),
            msg,
        };
        self.next += 1;
        let mut request = json!({"id": self.next, "cmd": cmd});
        if let (Some(request), Some(fields)) = (request.as_object_mut(), fields.as_object()) {
            request.extend(fields.clone());
        }
        let mut line = request.to_string();
        line.push('\n');
        self.reader
            .get_mut()
            .write_all(line.as_bytes())
            .map_err(|e| fail(e.to_string()))?;
        loop {
            let mut reply = String::new();
            let n = self
                .reader
                .read_line(&mut reply)
                .map_err(|e| fail(e.to_string()))?;
            if n == 0 {
                return Err(fail("the compositor closed the connection".into()));
            }
            let reply: Value = serde_json::from_str(&reply).map_err(|e| fail(e.to_string()))?;
            if reply.get("id").and_then(Value::as_u64) != Some(self.next) {
                continue;
            }
            if let Some(ok) = reply.get("ok") {
                return Ok(ok.clone());
            }
            let err = &reply["err"];
            return Err(Failure {
                code: err["code"].as_str().unwrap_or("?").into(),
                msg: err["msg"].as_str().unwrap_or("?").into(),
            });
        }
    }
}
