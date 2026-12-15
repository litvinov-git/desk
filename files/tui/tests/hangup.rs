//! How the program ends when its terminal goes away or a signal asks, each on a pseudo-terminal of its own.

use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::FromRawFd,
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// The two ends of a new pseudo-terminal: ours, and the program's.
fn pty() -> (File, File) {
    let (mut ours, mut theirs) = (0, 0);
    let size = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: two places for the descriptors; no name and no modes are asked for.
    let made = unsafe { libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null(), &size) };
    assert_eq!(made, 0, "{}", io::Error::last_os_error());
    // SAFETY: openpty succeeded, so both are open and nobody else's. Ours must not reach the program.
    unsafe {
        libc::fcntl(ours, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(theirs, libc::F_SETFD, libc::FD_CLOEXEC);
        (File::from_raw_fd(ours), File::from_raw_fd(theirs))
    }
}

/// Start the program in `dir` and wait until it has drawn. With `ignore_hangup` it starts as under `nohup`.
fn start(dir: &Path, ignore_hangup: bool) -> (File, Child) {
    let (mut ours, theirs) = pty();
    let mut command = Command::new(env!("CARGO_BIN_EXE_desk-files"));
    command
        .arg(dir)
        .env("HOME", dir)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::from(theirs.try_clone().unwrap()))
        .stdout(Stdio::from(theirs.try_clone().unwrap()))
        .stderr(Stdio::from(theirs));
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(move || {
            let hangup = if ignore_hangup { libc::SIG_IGN } else { libc::SIG_DFL };
            libc::signal(libc::SIGHUP, hangup);
            // The pseudo-terminal becomes the controlling one, as `/dev/tty` and the hang-up need.
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().unwrap();
    drop(command);

    // Read while waiting, so that it is not blocked on a full terminal.
    let mut seen = Vec::new();
    let mut buffer = [0; 4096];
    while !String::from_utf8_lossy(&seen).contains("\x1b[?1049h") {
        let read = ours.read(&mut buffer).expect("the program left before drawing");
        seen.extend_from_slice(&buffer[..read]);
    }
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "left early");
    (ours, child)
}

fn end(mut child: Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("still running");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn signal(child: &Child, signal: i32) {
    // SAFETY: the process is our child and not yet waited for.
    assert_eq!(unsafe { libc::kill(child.id() as i32, signal) }, 0);
}

fn partial_copy(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .unwrap()
        .any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".desk-files-partial."))
}

#[test]
fn ends_by_the_hangup_when_the_terminal_goes_away() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, child) = start(dir.path(), false);
    drop(ours);
    assert_eq!(end(child).signal(), Some(libc::SIGHUP));
}

#[test]
fn ends_without_the_signal_too() {
    let dir = tempfile::tempdir().unwrap();
    let (ours, child) = start(dir.path(), true);
    drop(ours);
    assert_eq!(end(child).code(), Some(1));
}

#[test]
fn ends_by_sigterm() {
    let dir = tempfile::tempdir().unwrap();
    let (_ours, child) = start(dir.path(), false);
    signal(&child, libc::SIGTERM);
    assert_eq!(end(child).signal(), Some(libc::SIGTERM));
}

#[test]
fn a_hangup_cancels_the_copy_under_way() {
    // On disk, not in a `/tmp` in memory. The file is sparse, but its copy is not.
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    File::create(dir.path().join("big")).unwrap().set_len(4 << 30).unwrap();
    let (mut ours, child) = start(dir.path(), false);
    ours.write_all(b"/a:cp copy\r").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !partial_copy(dir.path()) {
        assert!(Instant::now() < deadline, "no copy started");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(ours);
    assert_eq!(end(child).signal(), Some(libc::SIGHUP));
    assert!(!partial_copy(dir.path()) && !dir.path().join("copy").exists());
    assert!(dir.path().join("big").exists());
}
