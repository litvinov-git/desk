//! Moving about: between directories, over the list, and what the line says.

use super::*;

impl Session {
    /// Enter `dir`, remembering where from.
    pub(super) fn go(&mut self, dir: PathBuf, highlight: Option<&Path>) -> Effect {
        let from = (self.dir.clone(), self.highlighted().map(|e| e.path.clone()));
        let moved = dir != self.dir || self.showing_marks;
        match self.load(&dir) {
            Ok(()) => {
                if moved {
                    self.history.push(from);
                }
                if let Some(path) = highlight {
                    self.highlight(path);
                }
                Effect::Line { cursor: 0 }
            }
            Err(e) => self.error(format!("{}: {e}", printable(dir.as_os_str()))),
        }
    }

    pub(super) fn back(&mut self) -> Effect {
        while let Some((dir, highlight)) = self.history.pop() {
            if self.load(&dir).is_ok() {
                if let Some(path) = highlight {
                    self.highlight(&path);
                }
                break;
            }
        }
        Effect::Line { cursor: 0 }
    }

    pub fn parent(&mut self) -> Effect {
        if self.showing_marks {
            self.close_marks();
            return Effect::Line { cursor: 0 };
        }
        let from = self.dir.clone();
        match from.parent() {
            Some(parent) => self.go(parent.to_path_buf(), Some(&from)),
            None => Effect::None,
        }
    }

    /// Enter on a plain line, or a click: enter the directory, open the file.
    pub fn activate(&mut self) -> Effect {
        let Some(entry) = self.highlighted() else { return Effect::None };
        let (path, is_dir, broken) = (entry.path.clone(), entry.is_dir(), entry.kind == listing::Kind::BrokenLink);
        if broken {
            self.error(format!("{} leads nowhere", name_of(&path)))
        } else if is_dir {
            self.go(path, None)
        } else {
            self.open(vec![path])
        }
    }

    /// Quit where the highlight is (broot's `alt-enter`): the shell goes into the directory, or the file is opened.
    pub fn leave_at_highlight(&mut self) -> Effect {
        match self.highlighted().map(|e| (e.path.clone(), e.is_dir())) {
            Some((path, true)) => self.cd(path),
            Some((path, false)) => match self.open(vec![path]) {
                Effect::Open(programs) => Effect::Quit(Exit { run: programs, ..Exit::default() }),
                other => other,
            },
            None => self.cd(self.dir.clone()),
        }
    }

    pub(super) fn cd(&mut self, dir: PathBuf) -> Effect {
        if !self.outcmd {
            return self.error("to change the shell's directory, start with the `fm` shell function");
        }
        let mut shell = b"cd -- ".to_vec();
        shell.extend(template::quote(dir.as_os_str()));
        shell.push(b'\n');
        Effect::Quit(Exit { shell, ..Exit::default() })
    }

    pub(super) fn open(&mut self, paths: Vec<PathBuf>) -> Effect {
        if paths.len() > OPEN_LIMIT {
            return self.error(format!("not opening {} at once", plural(paths.len(), "entry")));
        }
        let programs = paths.into_iter().map(|path| {
            let mut argv: Vec<OsString> = self.config.opener.iter().map(Into::into).collect();
            argv.push(path.into_os_string());
            Program { argv, dir: self.dir.clone() }
        });
        Effect::Open(programs.collect())
    }

    // --- the highlight and marks

    /// Move the highlight by `rows`, stopping at the ends.
    pub fn move_by(&mut self, rows: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(rows).min(last);
    }

    /// Put the highlight on a row of [`Session::shown`].
    pub fn set_cursor(&mut self, row: usize) {
        if row < self.shown.len() {
            self.cursor = row;
        }
    }

    // --- the line

    pub fn set_line(&mut self, text: &str) {
        if text == self.line {
            return;
        }
        let before = line::parse(&self.line).filter;
        let filter = line::parse(text).filter;
        self.line = text.to_owned();
        self.status = Status::Empty;
        if filter != before {
            let at = self.highlighted().map(|e| e.path.clone());
            let (shown, best) = filter::apply(&self.entries, &filter);
            self.shown = shown;
            self.cursor = best;
            if filter.is_empty()
                && let Some(path) = at
            {
                self.highlight(&path);
            }
        }
    }

    /// One step of Esc: the last part of the line, the list of marks, the marks seen, the directory before, the marks
    /// not seen. Never quits.
    pub fn escape(&mut self) -> Effect {
        self.status = Status::Empty;
        if !self.line.is_empty() {
            let text = line::unwind(&self.line);
            self.set_line(&text);
        } else if self.showing_marks {
            self.close_marks();
        } else if self.marks.len() > self.marked_elsewhere() {
            let shown: BTreeSet<&Path> = self.shown.iter().map(|&i| self.entries[i].path.as_path()).collect();
            self.marks.retain(|m| !shown.contains(m.as_path()));
        } else if !self.history.is_empty() {
            return self.back();
        } else {
            self.marks.clear();
        }
        Effect::Line { cursor: self.line.chars().count() }
    }
}
