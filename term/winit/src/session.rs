//! A program and the terminal it writes to, with or without a window.

use std::io;

use term_core::{Copy, Term};

use crate::{daemon::Launch, pty};

/// Output taken between two looks at the windows' own events.
const BURST: usize = 4 * 1024 * 1024;

pub struct Session {
    pub term: Term,
    pub pty: pty::Pty,
    pub grid: (u16, u16),
    /// The size of a cell in pixels, zero until a window has had one.
    pub cell: (u32, u32),
    /// What the program last called itself.
    pub title: Option<String>,
    /// What the program copied, until a window takes it.
    pub copies: Vec<Copy>,
    /// The program rang, and no window has answered yet.
    pub bell: bool,
}

/// What a [`Session::read`] found.
pub struct Read {
    pub any: bool,
    /// Some is left.
    pub more: bool,
}

impl Session {
    pub fn start(
        launch: &Launch,
        (cols, rows): (u16, u16),
        cell: (u32, u32),
        wake: impl Fn(bool) + Clone + Send + 'static,
    ) -> io::Result<Self> {
        let mut term = Term::new(cols, rows).map_err(io::Error::other)?;
        if cell != (0, 0) {
            term.resize(cols, rows, cell).map_err(io::Error::other)?;
        }
        let pty = pty::Pty::spawn(launch, cols, rows, cell, wake)?;
        Ok(Self { term, pty, grid: (cols, rows), cell, title: None, copies: Vec::new(), bell: false })
    }

    /// Takes the waiting output.
    pub fn read(&mut self) -> Read {
        let mut taken = 0;
        while taken < BURST {
            let Ok(bytes) = self.pty.output.try_recv() else { break };
            taken += bytes.len().max(pty::CHUNK / 16);
            let out = self.term.feed(&bytes);
            self.pty.write(out.reply);
            self.copies.extend(out.copies);
            self.bell |= out.bell;
            if out.title.is_some() {
                self.title = out.title;
            }
        }
        Read { any: taken > 0, more: taken >= BURST }
    }
}
