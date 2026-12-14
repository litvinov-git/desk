//! The client's end of the socket, blocking: for the tools that ask the compositor something.

use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{Command, Outcome, Reply, Request, encode};

/// `$COMPOSITOR_SOCKET`, which everything the compositor starts has.
pub fn socket() -> Option<PathBuf> {
    std::env::var_os("COMPOSITOR_SOCKET").map(PathBuf::from)
}

/// Asks the compositor of `$COMPOSITOR_SOCKET` one thing and returns its answer; `None` under another compositor, or
/// when it refuses or does not answer within `wait`.
pub fn ask<T: DeserializeOwned>(command: Command, wait: Duration) -> Option<T> {
    match Client::connect(&socket()?, Some(wait))
        .ok()?
        .call(command)
        .ok()?
    {
        Outcome::Ok(value) => serde_json::from_value(value).ok(),
        Outcome::Err(_) => None,
    }
}

/// A connection to the compositor.
pub struct Client {
    stream: BufReader<UnixStream>,
    /// The number of the last request.
    last: u64,
}

impl Client {
    /// `wait` bounds each read and write; without it they block.
    pub fn connect(path: &Path, wait: Option<Duration>) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(wait)?;
        stream.set_write_timeout(wait)?;
        Ok(Self {
            stream: BufReader::new(stream),
            last: 0,
        })
    }

    /// Sends a command without waiting; returns the number its reply will carry, counting from 1.
    pub fn send(&mut self, command: Command) -> io::Result<u64> {
        self.last += 1;
        self.stream.get_mut().write_all(&encode(&Request {
            id: self.last,
            command,
        }))?;
        Ok(self.last)
    }

    /// The next line the compositor sends: a reply, or after `subscribe` an event.
    pub fn line(&mut self) -> io::Result<String> {
        let mut line = String::new();
        if self.stream.read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the compositor closed the connection",
            ));
        }
        Ok(line)
    }

    /// Sends a command and waits for its reply.
    pub fn call(&mut self, command: Command) -> io::Result<Outcome> {
        let id = self.send(command)?;
        self.reply(id)
    }

    /// `call` with a request given as its fields (`cmd` among them), for one this protocol may not know.
    pub fn call_fields(&mut self, mut fields: Map<String, Value>) -> io::Result<Outcome> {
        self.last += 1;
        fields.insert("id".into(), self.last.into());
        self.stream.get_mut().write_all(&encode(&fields))?;
        self.reply(self.last)
    }

    /// Reads until the reply numbered `id`; whatever else comes before it is left.
    fn reply(&mut self, id: u64) -> io::Result<Outcome> {
        loop {
            let reply: Reply = serde_json::from_str(&self.line()?)?;
            if reply.id == id {
                return Ok(reply.outcome);
            }
        }
    }
}
