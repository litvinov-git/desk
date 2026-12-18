//! The blocking client of the control socket, for `notifctl` and for the hub's center (on a thread of its own).

use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
};

use serde::de::DeserializeOwned;

use crate::wire::{Command, Event, Outcome, Reply, Request, Snapshot};

/// What went wrong asking.
#[derive(Debug)]
pub enum ClientError {
    /// The socket: not there (no daemon), or it broke.
    Io(io::Error),
    /// The daemon answered with something that is not a reply to this.
    Protocol(String),
    /// The daemon said no.
    Refused(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Io(e) => write!(f, "{e}"),
            ClientError::Protocol(m) => write!(f, "unexpected answer: {m}"),
            ClientError::Refused(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(e: io::Error) -> Self {
        ClientError::Io(e)
    }
}

pub struct Client {
    reader: BufReader<UnixStream>,
    next: u64,
}

impl Client {
    pub fn connect(path: &Path) -> Result<Client, ClientError> {
        let stream = UnixStream::connect(path)?;
        Ok(Client { reader: BufReader::new(stream), next: 1 })
    }

    /// Lets a request or its answer take at most `timeout` (none: as long as it takes), so that a daemon that hangs does
    /// not hang the asker.
    pub fn set_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        let stream = self.reader.get_ref();
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)
    }

    fn read_line(&mut self) -> Result<String, ClientError> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(ClientError::Io(io::ErrorKind::UnexpectedEof.into()));
        }
        Ok(line)
    }

    /// Asks, and gives the answer's value.
    pub fn ask(&mut self, command: Command) -> Result<serde_json::Value, ClientError> {
        let id = self.next;
        self.next += 1;
        let mut line = serde_json::to_vec(&Request { id, command }).expect("wire types serialize");
        line.push(b'\n');
        self.reader.get_mut().write_all(&line)?;
        loop {
            let text = self.read_line()?;
            // Events are skipped here: they have no id.
            let Ok(reply) = serde_json::from_str::<Reply>(&text) else {
                if serde_json::from_str::<Event>(&text).is_ok() {
                    continue;
                }
                return Err(ClientError::Protocol(text.trim().to_string()));
            };
            if reply.id != id {
                // The daemon could not read the request at all: it has no id to answer with.
                if let (0, Outcome::Err(e)) = (reply.id, &reply.outcome) {
                    return Err(ClientError::Refused(e.msg.clone()));
                }
                continue;
            }
            return match reply.outcome {
                Outcome::Ok(value) => Ok(value),
                Outcome::Err(e) => Err(ClientError::Refused(e.msg)),
            };
        }
    }

    /// Asks and reads the answer as `T`.
    pub fn ask_as<T: DeserializeOwned>(&mut self, command: Command) -> Result<T, ClientError> {
        let value = self.ask(command)?;
        serde_json::from_value(value).map_err(|e| ClientError::Protocol(e.to_string()))
    }

    /// Subscribes: the snapshot, and the connection to read events from.
    pub fn subscribe(mut self) -> Result<(Snapshot, Events), ClientError> {
        let snapshot = self.ask_as(Command::Subscribe)?;
        Ok((snapshot, Events { reader: self.reader }))
    }
}

/// The events of a subscribed connection, blocking; ends when the daemon goes.
pub struct Events {
    reader: BufReader<UnixStream>,
}

impl Events {
    /// Another handle on the connection: `shutdown` on it ends a blocked read from another thread.
    pub fn stream(&self) -> io::Result<UnixStream> {
        self.reader.get_ref().try_clone()
    }

    /// Lets `read` end after `timeout` with an error of kind `WouldBlock`/`TimedOut`.
    pub fn set_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        self.reader.get_ref().set_read_timeout(timeout)
    }
}

impl Iterator for Events {
    type Item = Result<Event, ClientError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) => return Some(Err(e.into())),
            }
            // A line that is not a known event is a newer daemon's: skipped.
            if let Ok(event) = serde_json::from_str::<Event>(&line) {
                return Some(Ok(event));
            }
        }
    }
}
