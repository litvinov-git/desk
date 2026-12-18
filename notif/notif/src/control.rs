//! The control socket: line-delimited JSON on a stream socket in the runtime directory, mode 0600. One thread
//! listens; one thread per connection reads requests and hands them to the main loop (which owns all the state).

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

use notif_core::wire::{Command, ErrorCode, MAX_LINE, Reply, Request};

use crate::daemon::Msg;

/// More connections than this are refused: a client cannot make the daemon spawn threads without end.
const MAX_CONNECTIONS: usize = 32;

/// Binds the socket, replacing what a dead daemon left. Only the daemon holding the bus name may call this.
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Accepts connections on a thread of its own.
pub fn serve(listener: UnixListener, tx: Sender<Msg>) {
    let open = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                open.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let (tx, open) = (tx.clone(), open.clone());
            thread::spawn(move || {
                let _ = connection(stream, &tx);
                open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
}

fn connection(stream: UnixStream, tx: &Sender<Msg>) -> io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        let mut line = Vec::new();
        // One more than the longest line: a longer one is told by its length, never held.
        let read = reader.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        } else if line.len() > MAX_LINE {
            write(&mut out, &Reply::err(0, ErrorCode::TooLong, "line too long"))?;
            return Ok(());
        }
        if line.is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_slice(&line) {
            Ok(request) => request,
            Err(err) => {
                let id = serde_json::from_slice::<serde_json::Value>(&line)
                    .ok()
                    .and_then(|v| v.get("id")?.as_u64())
                    .unwrap_or(0);
                write(&mut out, &Reply::err(id, ErrorCode::BadJson, err.to_string()))?;
                continue;
            }
        };
        let subscribe = request.command == Command::Subscribe;
        let (reply, answer) = mpsc::channel();
        let stream = subscribe.then(|| stream.try_clone()).transpose()?;
        if tx.send(Msg::Control { request, stream, reply }).is_err() {
            return Ok(());
        }
        match answer.recv() {
            Ok(reply) => write(&mut out, &reply)?,
            // The loop dropped the reply: it answered a subscription itself and holds the stream now.
            Err(_) => return Ok(()),
        }
    }
}

fn write(out: &mut UnixStream, reply: &Reply) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply).expect("wire types serialize");
    line.push(b'\n');
    out.write_all(&line)
}
