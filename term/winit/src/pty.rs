//! The shell on a pseudoterminal. Reading, writing and waiting each have a thread, so that the window
//! never blocks on the program.

use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
    sync::mpsc::{Receiver, Sender, channel, sync_channel},
    thread,
};

pub const CHUNK: usize = 64 * 1024;

pub struct Pty {
    master: File,
    input: Sender<Vec<u8>>,
    /// The program's output; bounded, so a program faster than the screen waits.
    pub output: Receiver<Vec<u8>>,
}

fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_col: cols, ws_row: rows, ws_xpixel: 0, ws_ypixel: 0 }
}

impl Pty {
    /// Runs the command, or the user's shell if it is empty. `wake` is called from another thread
    /// after output arrives, with `false`, and when the program has ended, with `true`.
    pub fn spawn(
        command: &[String],
        cols: u16,
        rows: u16,
        wake: impl Fn(bool) + Clone + Send + 'static,
    ) -> io::Result<Self> {
        let (mut master, mut slave) = (0, 0);
        let size = winsize(cols, rows);
        // SAFETY: the pointers are valid for the call; no name or termios is asked for.
        if unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &size) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openpty returned two descriptors that nothing else owns.
        let (master, slave) = unsafe { (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        // SAFETY: a flag on an open descriptor.
        unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let (program, args) = command.split_first().map_or((&shell, &[][..]), |(p, a)| (p, a));
        let mut command = Command::new(program);
        command
            .args(args)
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
        let mut child = command.spawn()?;
        // It holds the slave side, which would keep the master from ever reading the end.
        drop(command);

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
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                if to_main.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
                woken(false);
            }
        });
        thread::spawn(move || {
            let _ = child.wait();
            wake(true);
        });

        Ok(Self { master, input, output })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes);
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let size = winsize(cols, rows);
        // SAFETY: the request reads one winsize.
        unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }
}
