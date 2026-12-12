//! `allow` and `grant`: asking the compositor for a grant for a process.

use std::{
    ffi::CString,
    fs::File,
    io::Read,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::PermissionsExt,
    },
    path::{Path, PathBuf},
};

use serde_json::json;

use crate::{
    conn::Conn,
    grammar::{self, Terms},
};

/// A program found in the user's `PATH`, opened.
struct Found {
    path: PathBuf,
    file: File,
}

fn find(name: &str) -> Result<Found, String> {
    let candidates: Vec<PathBuf> = if name.contains('/') {
        vec![PathBuf::from(name)]
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .collect()
    };
    for candidate in candidates {
        let Ok(file) = File::open(&candidate) else {
            continue;
        };
        let Ok(meta) = file.metadata() else { continue };
        if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
            let path = candidate.canonicalize().unwrap_or(candidate);
            return Ok(Found { path, file });
        }
    }
    Err(format!(
        "\"{name}\" is not a program in PATH (aliases and functions do not exist here: wrap them)"
    ))
}

fn show(terms: &Terms) -> String {
    let time = terms
        .ttl
        .map_or("until it exits".to_string(), |s| format!("for {s} s"));
    let kids = if terms.descendants {
        "and what it starts"
    } else {
        "alone"
    };
    format!(
        "{} ({}), {}, {}",
        terms.ring.name(),
        scopes(terms),
        time,
        kids
    )
}

fn scopes(terms: &Terms) -> String {
    terms
        .ring
        .scopes()
        .iter()
        .map(|s| s.name())
        .collect::<Vec<_>>()
        .join(" ")
}

fn grant_request(
    conn: &mut Conn,
    terms: &Terms,
    pid: u32,
    command: &[String],
) -> Result<(), String> {
    let scopes: Vec<&str> = terms.ring.scopes().iter().map(|s| s.name()).collect();
    conn.call(
        "grant",
        json!({
            "scopes": scopes,
            "ttl": terms.ttl,
            "pid": pid,
            "descendants": terms.descendants,
            "command": command,
        }),
    )
    .map(|_| ())
    .map_err(|f| format!("{}: {}", f.code, f.msg))
}

/// Runs the command, started only once it has its grant, and returns its exit code.
pub fn allow(conn: &mut Conn, args: &[String]) -> Result<i32, String> {
    let allow = grammar::allow(args)?;
    let found = find(&allow.command[0])?;
    // For the prompt: the resolved program, then the arguments as they are.
    let mut shown = allow.command.clone();
    shown[0] = found.path.display().to_string();
    let mut first = [0u8; 2];
    let script = (&found.file).read(&mut first).is_ok_and(|n| n == 2) && &first == b"#!";
    eprintln!(
        "cctl: asking for {} for {}",
        show(&allow.terms),
        found.path.display()
    );

    let mut ends = [0 as libc::c_int; 2];
    // Safety: `ends` has room for two descriptors.
    if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // Safety: just made, owned by nobody else.
    let (read_end, write_end) =
        unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };

    // The file that was found is the one that runs, except for scripts, which
    // the interpreter must open by name.
    let target = if script {
        found.path.display().to_string()
    } else {
        format!("/proc/self/fd/{}", found.file.as_raw_fd())
    };
    // Not `Command`: its spawn waits for the exec, and the child must wait for
    // the grant first. Everything the child needs is made before the fork.
    let cstr = |s: &str| CString::new(s).map_err(|_| "an argument holds a NUL byte".to_string());
    let target = cstr(&target)?;
    let argv: Vec<CString> = allow
        .command
        .iter()
        .map(|a| cstr(a))
        .collect::<Result<_, _>>()?;
    let mut pointers: Vec<*const libc::c_char> = argv.iter().map(|a| a.as_ptr()).collect();
    pointers.push(std::ptr::null());
    let (rfd, wfd) = (read_end.as_raw_fd(), write_end.as_raw_fd());
    // Safety: this program has one thread. The child only makes
    // async-signal-safe calls, then execs or exits; it waits for the go-ahead
    // and dies if there is none.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if pid == 0 {
        unsafe {
            libc::close(wfd);
            let mut byte = 0u8;
            if libc::read(rfd, (&raw mut byte).cast(), 1) != 1 {
                libc::_exit(126);
            }
            libc::execv(target.as_ptr(), pointers.as_ptr());
            libc::_exit(127);
        }
    }
    drop(read_end);
    drop(found);

    // From here on the child's own interrupts are its business.
    // Safety: ignoring a signal is always allowed.
    unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
    match grant_request(conn, &allow.terms, pid as u32, &shown) {
        Ok(()) => {
            // Safety: one byte from a valid buffer to our own pipe.
            unsafe { libc::write(write_end.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        }
        Err(why) => {
            drop(write_end);
            wait(pid);
            return Err(why);
        }
    }
    drop(write_end);
    Ok(wait(pid))
}

/// Waits for the child; its exit code, or 128 plus the signal that ended it.
fn wait(pid: libc::pid_t) -> i32 {
    let mut status = 0;
    loop {
        // Safety: `status` is valid for the call.
        if unsafe { libc::waitpid(pid, &mut status, 0) } >= 0 {
            break;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return 1;
        }
    }
    if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else {
        128 + libc::WTERMSIG(status)
    }
}

/// The nearest ancestor of this process whose program is called `name`.
fn ancestor_named(name: &str) -> Option<u32> {
    // Safety: no arguments, cannot fail.
    let mut pid = unsafe { libc::getppid() } as u32;
    for _ in 0..64 {
        if pid <= 1 {
            return None;
        }
        // By the real executable: a process names itself as it likes.
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        let exe = exe.to_string_lossy();
        let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
        if Path::new(exe).file_name().is_some_and(|n| n == name) {
            return Some(pid);
        }
        pid = parent_of(pid)?;
    }
    None
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in parentheses and may hold anything; the fields follow it.
    let after = &stat[stat.rfind(')')? + 2..];
    after.split(' ').nth(1)?.parse().ok()
}

pub fn grant(conn: &mut Conn, args: &[String]) -> Result<(), String> {
    let grant = grammar::grant(args)?;
    let pid = match (grant.terms.pid, &grant.name) {
        (Some(pid), _) => pid,
        (None, Some(name)) => ancestor_named(name)
            .ok_or_else(|| format!("no ancestor of this process runs \"{name}\""))?,
        (None, None) => return Err("name a program or `pid N`".into()),
    };
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map_or("?".into(), |p| p.display().to_string());
    eprintln!(
        "cctl: asking for {} for process {pid} ({exe})",
        show(&grant.terms)
    );
    grant_request(conn, &grant.terms, pid, &[])
}
