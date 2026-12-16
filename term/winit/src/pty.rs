//! The shell on a pseudoterminal. Reading, writing and waiting each have a thread, so that the window
//! never blocks on the program.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, PipeWriter, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel, sync_channel},
    },
    thread,
};

use crate::daemon::Launch;

pub const CHUNK: usize = 64 * 1024;

/// Dropping it hangs up the terminal, as closing its window should.
pub struct Pty {
    master: File,
    input: Sender<Vec<u8>>,
    /// The program's output; bounded, so a program faster than the screen waits.
    pub output: Receiver<Vec<u8>>,
    /// The program's process group, and whether the program is gone.
    group: libc::pid_t,
    ended: Arc<AtomicBool>,
    /// Closed with this, which ends the reading thread and so its hold on the terminal.
    _open: PipeWriter,
}

impl Drop for Pty {
    fn drop(&mut self) {
        // A writer stuck on a program that reads nothing would keep the terminal open.
        if !self.ended.load(Ordering::Acquire) {
            // SAFETY: a signal to the group this child leads; it has not been waited for.
            unsafe { libc::kill(-self.group, libc::SIGHUP) };
        }
    }
}

/// Programs that draw pictures work out a cell's size from the pixels; zero says they are not known.
fn winsize(cols: u16, rows: u16, cell: (u32, u32)) -> libc::winsize {
    let pixels = |count: u16, cell: u32| u16::try_from(u32::from(count).saturating_mul(cell)).unwrap_or(0);
    libc::winsize { ws_col: cols, ws_row: rows, ws_xpixel: pixels(cols, cell.0), ws_ypixel: pixels(rows, cell.1) }
}

/// Waits for output to read; false once the other end of `closed` is gone.
fn readable(master: &File, closed: &impl AsRawFd) -> bool {
    let wait = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    let mut fds = [wait(master.as_raw_fd()), wait(closed.as_raw_fd())];
    loop {
        // SAFETY: two entries of open descriptors.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } >= 0 {
            return fds[1].revents == 0;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

impl Pty {
    /// Ends a program that has nothing to lose, giving it no chance to write anything.
    pub fn discard(self) {
        if !self.ended.load(Ordering::Acquire) {
            // SAFETY: as in `drop`.
            unsafe { libc::kill(-self.group, libc::SIGKILL) };
        }
    }

    /// Runs the launch's command, or the user's shell if it is empty. `wake` is called from another
    /// thread after output arrives, with `false`, and when the program has ended, with `true`.
    pub fn spawn(
        launch: &Launch,
        cols: u16,
        rows: u16,
        cell: (u32, u32),
        wake: impl Fn(bool) + Clone + Send + 'static,
    ) -> io::Result<Self> {
        let (mut master, mut slave) = (0, 0);
        let size = winsize(cols, rows, cell);
        // SAFETY: the pointers are valid for the call; no name or termios is asked for.
        if unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &size) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openpty returned two descriptors that nothing else owns.
        let (master, slave) = unsafe { (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        // SAFETY: a flag on an open descriptor.
        unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

        let shell = match &launch.env {
            Some(env) => env.iter().find(|(name, _)| name == "SHELL").map(|(_, value)| value.clone()),
            None => std::env::var_os("SHELL"),
        };
        let shell = shell.unwrap_or_else(|| OsString::from("/bin/sh"));
        let (program, args) = launch.command.split_first().map_or((&shell, &[][..]), |(p, a)| (p, a));
        let mut command = Command::new(program);
        command.args(args);
        if let Some(env) = &launch.env {
            command.env_clear().envs(env.iter().map(|(name, value)| (name, value)));
        }
        if let Some(cwd) = &launch.cwd {
            command.current_dir(cwd);
        }
        command
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let (closed, open) = io::pipe()?;
        let mut child = command.spawn()?;
        // It holds the slave side, which would keep the master from ever reading the end.
        drop(command);
        let group = child.id() as libc::pid_t;

        let (input, to_write) = channel::<Vec<u8>>();
        let mut writer = master.try_clone()?;
        thread::spawn(move || {
            for bytes in to_write {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        });

        let (to_main, output) = sync_channel(16);
        let mut reader = master.try_clone()?;
        let woken = wake.clone();
        thread::spawn(move || {
            let mut buffer = vec![0; CHUNK];
            // Ends with an error once the last holder of the slave side is gone.
            while readable(&reader, &closed) {
                let Ok(n @ 1..) = reader.read(&mut buffer) else { break };
                if to_main.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
                woken(false);
            }
        });
        let ended = Arc::new(AtomicBool::new(false));
        let gone = ended.clone();
        thread::spawn(move || {
            let _ = child.wait();
            gone.store(true, Ordering::Release);
            wake(true);
        });

        Ok(Self { master, input, output, group, ended, _open: open })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes);
        }
    }

    pub fn resize(&self, cols: u16, rows: u16, cell: (u32, u32)) {
        let size = winsize(cols, rows, cell);
        // SAFETY: the request reads one winsize.
        unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }
}
