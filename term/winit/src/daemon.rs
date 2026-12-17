//! One process for many windows: the socket, and what a client says on it. The server (`desk-term --server`) listens;
//! `desk-term --client` asks.
//!
//! A request is a list of strings, each ended by a zero byte: the protocol, the directory, how many
//! words the command has, the command, then the environment. The answer is `ok`, or why not.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        unix::ffi::{OsStrExt, OsStringExt},
        unix::fs::PermissionsExt,
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const PROTOCOL: &[u8] = b"desk-term 1";
const LIMIT: u64 = 1 << 20;

/// The program a window is to run, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// Empty for the user's shell.
    pub command: Vec<OsString>,
    /// `None` for this process's own.
    pub cwd: Option<PathBuf>,
    /// `None` for this process's own.
    pub env: Option<Vec<(OsString, OsString)>>,
}

/// A request for a window, to be answered once it is open.
#[derive(Debug)]
pub struct Request {
    pub launch: Launch,
    stream: UnixStream,
}

impl Request {
    pub fn answer(mut self, result: Result<(), &str>) {
        // A client that has gone needs no answer.
        let _ = self.stream.write_all(result.map_or_else(str::as_bytes, |()| b"ok"));
    }
}

/// One server per Wayland display, in the user's own runtime directory.
fn path() -> io::Result<PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    let mut name = OsString::from("desk-term-");
    name.push(
        env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into()).as_bytes().escape_ascii().to_string(),
    );
    name.push(".sock");
    Ok(PathBuf::from(runtime).join(name))
}

/// Takes requests from now on, each handed to `open` on a thread of its own.
pub fn listen(open: impl Fn(Request) + Send + 'static) -> io::Result<()> {
    listen_at(&path()?, open)
}

fn listen_at(path: &Path, open: impl Fn(Request) + Send + 'static) -> io::Result<()> {
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::other("a server is already running"));
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
            match receive(&stream) {
                Ok(Some(launch)) => open(Request { launch, stream }),
                // Someone only looking whether a server is there.
                Ok(None) => {}
                Err(error) => eprintln!("desk-term: a request: {error}"),
            }
        }
    });
    Ok(())
}

fn receive(stream: &UnixStream) -> io::Result<Option<Launch>> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut bytes = Vec::new();
    stream.take(LIMIT).read_to_end(&mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    decode(&bytes).map(Some).ok_or_else(|| io::Error::other("not a request"))
}

impl Launch {
    /// `command` run where and as this process is: its directory and environment.
    pub fn here(command: &[OsString]) -> Self {
        Self { command: command.to_vec(), cwd: env::current_dir().ok(), env: Some(env::vars_os().collect()) }
    }
}

/// Asks the server for a window running `command` (empty for the shell), as this process would. `None` if there is
/// no server to ask.
pub fn request(command: &[OsString]) -> Option<Result<(), String>> {
    send(&Launch::here(command))
}

/// Asks the server for a window. Answers once it is open. `None` if there is no server to ask: nothing was sent, so
/// the caller may start the program itself.
pub fn send(launch: &Launch) -> Option<Result<(), String>> {
    send_to(&path().ok()?, launch)
}

fn send_to(path: &Path, launch: &Launch) -> Option<Result<(), String>> {
    let mut stream = UnixStream::connect(path).ok()?;
    let mut ask = || -> io::Result<String> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.write_all(&encode(launch))?;
        stream.shutdown(Shutdown::Write)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    Some(match ask() {
        Ok(answer) if answer == "ok" => Ok(()),
        Ok(answer) if answer.is_empty() => Err("the server closed the connection".into()),
        Ok(answer) => Err(answer),
        Err(error) => Err(error.to_string()),
    })
}

fn encode(launch: &Launch) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut put = |field: &[u8]| {
        bytes.extend_from_slice(field);
        bytes.push(0);
    };
    put(PROTOCOL);
    put(launch.cwd.as_ref().map_or(&[], |d| d.as_os_str().as_bytes()));
    put(launch.command.len().to_string().as_bytes());
    for word in &launch.command {
        put(word.as_bytes());
    }
    for (name, value) in launch.env.iter().flatten() {
        put(&[name.as_bytes(), b"=", value.as_bytes()].concat());
    }
    bytes
}

fn decode(bytes: &[u8]) -> Option<Launch> {
    let mut fields = bytes.strip_suffix(&[0])?.split(|&b| b == 0);
    let owned = |field: &[u8]| OsString::from_vec(field.to_vec());
    if fields.next()? != PROTOCOL {
        return None;
    }
    let cwd = fields.next()?;
    let cwd = (!cwd.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(cwd)));
    let words: usize = std::str::from_utf8(fields.next()?).ok()?.parse().ok()?;
    let command: Vec<OsString> = fields.by_ref().take(words).map(owned).collect();
    if command.len() != words {
        return None;
    }
    let env = fields
        .map(|field| {
            // A name has at least one byte, which may itself be `=`.
            let at = 1 + field.get(1..)?.iter().position(|&b| b == b'=')?;
            Some((owned(&field[..at]), owned(&field[at + 1..])))
        })
        .collect::<Option<_>>()?;
    Some(Launch { command, cwd, env: Some(env) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_arrives_as_it_was_sent() {
        let launch = Launch {
            command: vec!["sh".into(), "-c".into(), String::new().into()],
            cwd: Some("/tmp/a b".into()),
            env: Some(vec![("A".into(), "1=2\n".into()), ("EMPTY".into(), String::new().into())]),
        };
        assert_eq!(decode(&encode(&launch)), Some(launch));
    }

    #[test]
    fn a_window_is_asked_for_and_answered() {
        let dir = env::temp_dir().join(format!("termlink-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.sock");
        let launch = Launch { command: vec!["top".into()], cwd: Some("/tmp".into()), env: Some(vec![]) };
        // No server: nothing is sent and the caller may start the program itself.
        assert_eq!(send_to(&path, &launch), None);
        let (seen, heard) = std::sync::mpsc::channel();
        let seen = std::sync::Mutex::new(seen);
        listen_at(&path, move |request| {
            seen.lock().unwrap().send(request.launch.clone()).unwrap();
            request.answer(Err("no room"));
        })
        .unwrap();
        assert_eq!(send_to(&path, &launch), Some(Err("no room".into())));
        assert_eq!(heard.recv().unwrap(), launch);
        // A second server for the same display is refused.
        assert!(listen_at(&path, |_| {}).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_request_cut_short_is_refused() {
        let bytes = encode(&Launch { command: vec!["a".into(), "b".into()], ..Launch::default() });
        for end in 0..bytes.len() - 3 {
            assert_eq!(decode(&bytes[..end]), None, "{end}");
        }
    }
}
