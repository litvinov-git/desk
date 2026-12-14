//! What a frontend shows and what its input does: the directory, the highlight, the marks, the input line, and the
//! verbs, carried out here or handed back as an [`Effect`].
//!
//! The rules: what is lit (marked, or named by labels on the line) is what a verb takes; with nothing lit it takes the
//! highlighted entry. Going somewhere (`focus`, `cd`, Enter on an empty line) follows the highlight and ignores marks.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
};

use crate::{
    config::Config,
    filter, label,
    line::{self, Line},
    listing::{self, Entry, Sort, SortKey, printable},
    ops,
    template::{self, Values},
    verb::{Action, ApplyTo, Builtin, External, Found, Verb},
};

/// Opening more at once than this is taken for a mistake.
const OPEN_LIMIT: usize = 20;

/// A program to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub argv: Vec<OsString>,
    pub dir: PathBuf,
}

/// What to do on the way out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Exit {
    /// Lines for the shell that started us (the shell function reads them).
    pub shell: Vec<u8>,
    /// Programs to run once the screen is given back.
    pub run: Vec<Program>,
    /// Bytes for standard output.
    pub print: Vec<u8>,
}

/// File operations, checked and ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Copy { pairs: Vec<Pair>, make: Option<PathBuf> },
    Move { pairs: Vec<Pair>, make: Option<PathBuf> },
    Trash(Vec<PathBuf>),
    Remove(Vec<PathBuf>),
    Rename { path: PathBuf, name: String },
    Create { path: PathBuf, edit: bool },
    Mkdir(PathBuf),
}

/// A question before an operation that cannot be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub question: String,
    /// What it would take, one per line.
    pub lines: Vec<String>,
    pub op: Op,
}

/// What the frontend is to do.
#[derive(Debug, PartialEq)]
pub enum Effect {
    None,
    /// The input line was replaced; put the cursor this many characters from its start.
    Line {
        cursor: usize,
    },
    /// Run these one after another with the terminal, then call [`Session::refresh`].
    Run(Vec<Program>),
    /// Start these on their own, without the terminal.
    Open(Vec<Program>),
    Confirm(Confirm),
    /// Carry out with [`Session::perform`], after showing that it is busy.
    Work(Op),
    Help,
    Quit(Exit),
}

/// The line under the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Empty,
    /// What Enter will do, or what happened.
    Info(String),
    Error(String),
}

pub struct Session {
    config: Config,
    /// Whether a shell is there to take commands.
    outcmd: bool,
    home: Option<PathBuf>,
    dir: PathBuf,
    /// The marked entries are listed instead of the directory.
    showing_marks: bool,
    entries: Vec<Entry>,
    sort: Sort,
    marks: Vec<PathBuf>,
    history: Vec<(PathBuf, Option<PathBuf>)>,
    line: String,
    shown: Vec<usize>,
    cursor: usize,
    status: Status,
}

/// `..` and `.` taken out as a shell's `cd` does, from the names alone.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn name_of(path: &Path) -> String {
    printable(path.file_name().unwrap_or(path.as_os_str()))
}

fn plural(n: usize, one: &str) -> String {
    match (n, one) {
        (1, _) => format!("1 {one}"),
        (_, "entry") => format!("{n} entries"),
        _ => format!("{n} {one}s"),
    }
}

/// The paths without those inside another of them: deleting or moving the outer one takes them.
fn outermost(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let all = paths.clone();
    paths.into_iter().filter(|p| !all.iter().any(|o| o != p && p.starts_with(o))).collect()
}

/// From where to where.
pub type Pair = (PathBuf, PathBuf);

/// Where each of `from` goes when sent to `typed`, and the directory to make first.
fn destinations(from: Vec<PathBuf>, typed: &str, base: &Path) -> Result<(Vec<Pair>, Option<PathBuf>), String> {
    let to = template::typed_path(typed, base);
    let into = |dir: &Path| -> Result<Vec<Pair>, String> {
        from.iter()
            .map(|f| Ok((f.clone(), dir.join(f.file_name().ok_or("the root cannot be moved or copied")?))))
            .collect()
    };
    let slash = typed.ends_with('/');
    let (pairs, make) = if to.is_dir() {
        (into(&to)?, None)
    } else if slash && !exists(&to) {
        (into(&to)?, Some(to))
    } else if from.len() == 1 && !slash {
        (vec![(from[0].clone(), to)], None)
    } else {
        return Err(format!("{} is not a directory", printable(to.as_os_str())));
    };
    let mut seen = BTreeSet::new();
    for (_, to) in &pairs {
        if exists(to) {
            return Err(format!("{} exists already", printable(to.as_os_str())));
        }
        if !seen.insert(to) {
            return Err(format!("two of them are called {}", name_of(to)));
        }
    }
    // Before anything is done, not halfway; nor is a directory made inside one of them.
    for (from, to) in &pairs {
        ops::not_into_itself(from, make.as_ref().unwrap_or(to)).map_err(|e| format!("{}: {e}", name_of(from)))?;
    }
    Ok((pairs, make))
}

impl Session {
    /// Start at `start`, or in its directory with it highlighted if it is not one.
    pub fn new(start: &Path, config: Config, outcmd: bool) -> std::io::Result<Self> {
        let start = normalize(start);
        let (dir, highlight) = if fs::metadata(&start)?.is_dir() {
            (start, None)
        } else {
            (start.parent().unwrap_or(Path::new("/")).to_path_buf(), Some(start))
        };
        let sort = Sort { key: config.sort, inverted: false };
        let mut session = Self {
            config,
            outcmd,
            home: std::env::var_os("HOME").map(PathBuf::from),
            dir: PathBuf::new(),
            showing_marks: false,
            entries: Vec::new(),
            sort,
            marks: Vec::new(),
            history: Vec::new(),
            line: String::new(),
            shown: Vec::new(),
            cursor: 0,
            status: Status::Empty,
        };
        session.load(&dir)?;
        if let Some(path) = highlight {
            session.highlight(&path);
        }
        Ok(session)
    }

    // --- what is shown

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn showing_marks(&self) -> bool {
        self.showing_marks
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn line(&self) -> &str {
        &self.line
    }

    /// How many entries the list has, filtered ones included: what the labels are made for.
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    /// The entries shown, in order, each with its place in the whole list (which gives its label).
    pub fn shown(&self) -> impl ExactSizeIterator<Item = (usize, &Entry)> {
        self.shown.iter().map(|&i| (i, &self.entries[i]))
    }

    /// The highlighted row of [`Session::shown`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn highlighted(&self) -> Option<&Entry> {
        self.shown.get(self.cursor).map(|&i| &self.entries[i])
    }

    pub fn marks(&self) -> &[PathBuf] {
        &self.marks
    }

    /// How many marked entries are not in the list shown.
    pub fn marked_elsewhere(&self) -> usize {
        self.marks.iter().filter(|m| !self.shown().any(|(_, e)| e.path == **m)).count()
    }

    /// The places in the whole list named by the labels on the line, and what is wrong with them.
    fn named(&self, parsed: &Line) -> (BTreeSet<usize>, Option<label::Error>) {
        let tokens = parsed.labels.iter().flatten().map(String::as_str);
        label::select(tokens, self.entries.len(), |i| self.shown.binary_search(&i).is_ok())
    }

    /// Which places in the whole list are lit: marked, or named on the line.
    pub fn lit(&self) -> BTreeSet<usize> {
        let mut lit = self.named(&line::parse(&self.line)).0;
        lit.extend(self.shown.iter().copied().filter(|&i| self.marks.contains(&self.entries[i].path)));
        lit
    }

    // --- the list

    fn read(&self, dir: &Path) -> std::io::Result<Vec<Entry>> {
        let mut entries = if self.showing_marks {
            self.marks.iter().filter_map(|m| Entry::at(m.clone()).ok()).collect()
        } else {
            listing::read(dir)?
        };
        listing::sort(&mut entries, self.sort);
        Ok(entries)
    }

    /// Show another listing. If it is not the one the labels on the line were typed against, they go.
    fn set_entries(&mut self, entries: Vec<Entry>) {
        let at = self.highlighted().map(|e| e.path.clone());
        let cursor = self.cursor;
        let relabelled = !entries.iter().map(|e| &e.path).eq(self.entries.iter().map(|e| &e.path));
        if relabelled && line::starts(&self.line).labels.is_some() {
            while line::starts(&self.line).labels.is_some() {
                self.line = line::unwind(&self.line);
            }
        }
        self.entries = entries;
        let (shown, best) = filter::apply(&self.entries, &line::parse(&self.line).filter);
        self.shown = shown;
        self.cursor = if at.is_some() { cursor.min(self.shown.len().saturating_sub(1)) } else { best };
        if let Some(path) = at {
            self.highlight(&path);
        }
    }

    fn highlight(&mut self, path: &Path) {
        if let Some(at) = self.shown.iter().position(|&i| self.entries[i].path == path) {
            self.cursor = at;
        }
    }

    fn load(&mut self, dir: &Path) -> std::io::Result<()> {
        let was = std::mem::replace(&mut self.showing_marks, false);
        match self.read(dir) {
            Ok(entries) => {
                self.dir = dir.to_path_buf();
                self.line.clear();
                self.entries.clear();
                self.shown.clear();
                self.cursor = 0;
                self.set_entries(entries);
                Ok(())
            }
            Err(e) => {
                self.showing_marks = was;
                Err(e)
            }
        }
    }

    /// Read what is shown again; a directory that is gone gives way to the nearest one above it.
    pub fn refresh(&mut self) {
        while !self.dir.is_dir() && self.dir.pop() {}
        self.marks.retain(|m| exists(m));
        if self.showing_marks && self.marks.is_empty() {
            self.showing_marks = false;
        }
        match self.read(&self.dir) {
            Ok(entries) => self.set_entries(entries),
            Err(e) => {
                self.set_entries(Vec::new());
                self.error(format!("{}: {e}", printable(self.dir.as_os_str())));
            }
        }
    }

    /// Enter `dir`, remembering where from.
    fn go(&mut self, dir: PathBuf, highlight: Option<&Path>) -> Effect {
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

    fn back(&mut self) -> Effect {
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

    fn cd(&mut self, dir: PathBuf) -> Effect {
        if !self.outcmd {
            return self.error("to change the shell's directory, start with the `fm` shell function");
        }
        let mut shell = b"cd -- ".to_vec();
        shell.extend(template::quote(dir.as_os_str()));
        shell.push(b'\n');
        Effect::Quit(Exit { shell, ..Exit::default() })
    }

    fn open(&mut self, paths: Vec<PathBuf>) -> Effect {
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

    fn mark(&mut self, path: PathBuf) {
        if !self.marks.contains(&path) {
            self.marks.push(path);
        }
    }

    fn toggle(&mut self, paths: &[PathBuf]) {
        let all = paths.iter().all(|p| self.marks.contains(p));
        for path in paths {
            if all {
                self.marks.retain(|m| m != path);
            } else {
                self.mark(path.clone());
            }
        }
    }

    /// Mark or unmark the highlighted entry and go to the next (`down`) or stay.
    pub fn toggle_highlighted(&mut self, down: bool) {
        if let Some(path) = self.highlighted().map(|e| e.path.clone()) {
            self.toggle(&[path]);
            if down {
                self.move_by(1);
            }
        }
    }

    fn close_marks(&mut self) {
        self.showing_marks = false;
        self.line.clear();
        self.refresh();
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

    // --- verbs

    pub fn error(&mut self, message: impl Into<String>) -> Effect {
        self.status = Status::Error(message.into());
        Effect::None
    }

    fn info(&mut self, message: impl Into<String>) {
        self.status = Status::Info(message.into());
    }

    fn done(&mut self) -> Effect {
        self.set_line("");
        Effect::Line { cursor: 0 }
    }

    /// The paths named by the labels on the line, in list order; `None` if there is no selection on it.
    fn labelled(&self, parsed: &Line) -> Result<Option<Vec<PathBuf>>, String> {
        let Some(tokens) = &parsed.labels else { return Ok(None) };
        if tokens.is_empty() {
            return Err("no labels after `/`".into());
        }
        match self.named(parsed) {
            (_, Some(e)) => Err(e.to_string()),
            (named, None) => Ok(Some(named.iter().map(|&i| self.entries[i].path.clone()).collect())),
        }
    }

    /// What a verb that works on entries takes.
    fn targets(&self, parsed: &Line) -> Result<Vec<PathBuf>, String> {
        let labelled = self.labelled(parsed)?;
        if labelled.is_none() && self.marks.is_empty() {
            return Ok(self.highlighted().map(|e| e.path.clone()).into_iter().collect());
        }
        let mut lit: BTreeSet<PathBuf> = self.marks.iter().cloned().collect();
        lit.extend(labelled.into_iter().flatten());
        // Those in the list in its order, then the others as marked.
        let mut targets: Vec<PathBuf> =
            self.entries.iter().filter(|e| lit.remove(&e.path)).map(|e| e.path.clone()).collect();
        targets.extend(self.marks.iter().filter(|m| lit.contains(*m)).cloned());
        Ok(targets)
    }

    /// What marking and going take: the labels, else the highlight; marks do not count.
    fn pointed(&self, parsed: &Line) -> Result<Vec<PathBuf>, String> {
        Ok(match self.labelled(parsed)? {
            Some(paths) => paths,
            None => self.highlighted().map(|e| e.path.clone()).into_iter().collect(),
        })
    }

    /// Enter.
    pub fn submit(&mut self) -> Effect {
        let parsed = line::parse(&self.line);
        match &parsed.verb {
            Some(invocation) if !invocation.name.is_empty() => {
                let verb = match self.config.verbs.find(&invocation.name) {
                    Found::Verb(verb) => verb.clone(),
                    Found::Several(names) => {
                        let message = format!("which one: {}?", names.join(", "));
                        return self.error(message);
                    }
                    Found::None => {
                        let message = format!("no verb `{}`", invocation.name);
                        return self.error(message);
                    }
                };
                let args = invocation.args.clone().unwrap_or_default();
                self.invoke(&verb, &args, &parsed)
            }
            _ if parsed.labels.is_some() => match self.labelled(&parsed) {
                Ok(paths) => {
                    for path in paths.into_iter().flatten() {
                        self.mark(path);
                    }
                    self.done()
                }
                Err(e) => self.error(e),
            },
            Some(_) => Effect::None,
            None => self.activate(),
        }
    }

    /// A verb's key. One that needs typing, or waits for Enter, is written on the line instead.
    pub fn press(&mut self, verb: &Verb) -> Effect {
        let parsed = line::parse(&self.line);
        let needs = !verb.args().is_empty();
        if !needs && verb.auto_exec {
            return self.invoke(verb, "", &parsed);
        }
        let starts = line::starts(&self.line);
        let head = self.line[..starts.verb.unwrap_or(self.line.len())].trim_end().to_owned();
        let target = self.targets(&parsed).ok().filter(|t| t.len() == 1).and_then(|mut t| t.pop());
        let default = verb.default_flag().zip(target.as_deref()).and_then(|(flag, path)| {
            let values = Values { root: &self.dir, args: &[], shell: false };
            template::expand(&[format!("{{{flag}}}")], &[path], &values).ok()?.pop()?.into_string().ok()
        });
        let default = default.unwrap_or_default();
        let mut text = format!("{head}{}:{}", if head.is_empty() { "" } else { " " }, verb.name);
        if needs {
            text.push(' ');
        }
        let start = text.chars().count();
        text.push_str(&default);
        // In a name to be changed, the cursor goes before the extension.
        let stem = Path::new(&default).file_stem().and_then(|s| s.to_str()).unwrap_or(&default);
        let cursor = start + stem.chars().count();
        self.set_line(&text);
        Effect::Line { cursor }
    }

    fn check_kind(verb: &Verb, targets: &[PathBuf]) -> Result<(), String> {
        let wrong = targets.iter().find(|t| match verb.apply_to {
            ApplyTo::Any => false,
            ApplyTo::File => t.is_dir(),
            ApplyTo::Directory => !t.is_dir(),
        });
        match wrong {
            Some(path) => Err(format!("{} is not for {}", verb.name, name_of(path))),
            None => Ok(()),
        }
    }

    fn invoke(&mut self, verb: &Verb, args: &str, parsed: &Line) -> Effect {
        match self.try_invoke(verb, args, parsed) {
            Ok(effect) => effect,
            Err(e) => self.error(e),
        }
    }

    fn try_invoke(&mut self, verb: &Verb, args: &str, parsed: &Line) -> Result<Effect, String> {
        let values = verb.parse_args(args)?;
        let builtin = match &verb.action {
            Action::External(external) => return self.external(verb, external, &values, parsed),
            Action::Builtin(builtin) => *builtin,
        };
        let first = |values: &[(String, String)]| values.first().map(|v| v.1.clone()).unwrap_or_default();
        let none = |parsed: &Line| match parsed.labels {
            Some(_) => Err(format!("{} takes no selection", verb.name)),
            None => Ok(()),
        };
        let some = |targets: Vec<PathBuf>| {
            if targets.is_empty() { Err("nothing is selected".to_owned()) } else { Ok(targets) }
        };
        let one = |targets: Vec<PathBuf>| match targets.len() {
            1 => Ok(targets[0].clone()),
            0 => Err("nothing is selected".to_owned()),
            n => Err(format!("{} takes one entry, not {n}", verb.name)),
        };
        use Builtin::*;
        Ok(match builtin {
            Open => {
                let targets = some(self.targets(parsed)?)?;
                Self::check_kind(verb, &targets)?;
                let effect = self.open(targets);
                if matches!(effect, Effect::Open(_)) {
                    self.set_line("");
                }
                effect
            }
            Focus => {
                let typed = first(&values);
                let path = if typed.is_empty() {
                    one(self.pointed(parsed)?)?
                } else {
                    normalize(&template::typed_path(&typed, &self.dir))
                };
                let meta = fs::metadata(&path).map_err(|e| format!("{}: {e}", printable(path.as_os_str())))?;
                if meta.is_dir() {
                    self.go(path, None)
                } else {
                    let parent = path.parent().ok_or("no directory")?.to_path_buf();
                    self.go(parent, Some(&path))
                }
            }
            Cd => {
                let typed = first(&values);
                let path = if !typed.is_empty() {
                    normalize(&template::typed_path(&typed, &self.dir))
                } else if parsed.labels.is_some() {
                    one(self.pointed(parsed)?)?
                } else {
                    self.dir.clone()
                };
                let dir = if path.is_dir() { path } else { path.parent().ok_or("no directory")?.to_path_buf() };
                if !dir.is_dir() {
                    return Err(format!("{} is not a directory", printable(dir.as_os_str())));
                }
                self.cd(dir)
            }
            Parent => {
                none(parsed)?;
                self.set_line("");
                self.parent()
            }
            Back => {
                none(parsed)?;
                self.set_line("");
                if self.showing_marks {
                    self.close_marks();
                    Effect::Line { cursor: 0 }
                } else {
                    self.back()
                }
            }
            Quit => Effect::Quit(Exit::default()),
            Help => {
                self.set_line("");
                Effect::Help
            }
            Create | Touch | Mkdir => {
                none(parsed)?;
                let path = template::typed_path(&first(&values), &self.dir);
                if exists(&path) {
                    return Err(format!("{} exists already", printable(path.as_os_str())));
                }
                if builtin != Mkdir && first(&values).ends_with('/') {
                    return Err("a file's name does not end with `/` (`mkdir` makes directories)".into());
                }
                Effect::Work(match builtin {
                    Mkdir => Op::Mkdir(path),
                    _ => Op::Create { path, edit: builtin == Create },
                })
            }
            Rename => {
                let path = one(self.targets(parsed)?)?;
                Self::check_kind(verb, std::slice::from_ref(&path))?;
                Effect::Work(Op::Rename { path, name: first(&values) })
            }
            Move | Copy => {
                let mut targets = some(self.targets(parsed)?)?;
                Self::check_kind(verb, &targets)?;
                if builtin == Move {
                    targets = outermost(targets);
                }
                let (pairs, make) = destinations(targets, &first(&values), &self.dir)?;
                Effect::Work(if builtin == Move { Op::Move { pairs, make } } else { Op::Copy { pairs, make } })
            }
            Trash => {
                let targets = outermost(some(self.targets(parsed)?)?);
                Self::check_kind(verb, &targets)?;
                Effect::Work(Op::Trash(targets))
            }
            Remove => {
                let targets = outermost(some(self.targets(parsed)?)?);
                Self::check_kind(verb, &targets)?;
                Effect::Confirm(self.confirm_removal(targets))
            }
            Mark | Unmark => {
                let paths = some(self.pointed(parsed)?)?;
                for path in paths {
                    if builtin == Mark {
                        self.mark(path);
                    } else {
                        self.marks.retain(|m| *m != path);
                    }
                }
                if self.showing_marks {
                    self.set_line("");
                    self.refresh();
                }
                self.done()
            }
            ToggleMark => {
                let paths = some(self.pointed(parsed)?)?;
                self.toggle(&paths);
                if parsed.labels.is_some() {
                    self.done()
                } else {
                    self.move_by(1);
                    Effect::None
                }
            }
            MarkAll => {
                let shown: Vec<PathBuf> = self.shown().map(|(_, e)| e.path.clone()).collect();
                for path in shown {
                    self.mark(path);
                }
                self.done()
            }
            Clear => {
                self.marks.clear();
                if self.showing_marks {
                    self.close_marks();
                }
                self.done()
            }
            Marks => {
                none(parsed)?;
                if !self.showing_marks && self.marks.is_empty() {
                    return Err("nothing is marked".into());
                }
                self.showing_marks = !self.showing_marks;
                self.set_line("");
                self.refresh();
                Effect::Line { cursor: 0 }
            }
            SortName | SortDate | SortSize | SortType | Invert => {
                none(parsed)?;
                let key = match builtin {
                    SortName => SortKey::Name,
                    SortDate => SortKey::Date,
                    SortSize => SortKey::Size,
                    SortType => SortKey::Type,
                    _ => self.sort.key,
                };
                self.sort = Sort { key, inverted: builtin == Invert && !self.sort.inverted };
                let effect = self.done();
                self.refresh();
                effect
            }
            Refresh => {
                let effect = self.done();
                self.refresh();
                effect
            }
            PrintPath => {
                let mut print = Vec::new();
                for path in some(self.targets(parsed)?)? {
                    print.extend_from_slice(path.as_os_str().as_bytes());
                    print.push(b'\n');
                }
                Effect::Quit(Exit { print, ..Exit::default() })
            }
        })
    }

    /// The programs of an external verb for these entries.
    fn programs(
        &self,
        external: &External,
        args: &[String],
        values: &[(String, String)],
        targets: &[PathBuf],
    ) -> Result<Vec<Program>, String> {
        let each = targets.len() > 1 && template::per_entry(&external.command, args);
        let runs: Vec<Vec<&Path>> = if each {
            targets.iter().map(|t| vec![t.as_path()]).collect()
        } else {
            vec![targets.iter().map(PathBuf::as_path).collect()]
        };
        let filling = Values { root: &self.dir, args: values, shell: external.parent_shell };
        runs.iter()
            .map(|entries| {
                let argv = template::expand(&external.command, entries, &filling)?;
                let argv = if external.parent_shell {
                    argv
                } else {
                    template::resolve_variables(argv, |name| std::env::var(name).ok())
                };
                let dir = match &external.working_dir {
                    Some(pattern) => {
                        let plain = Values { shell: false, ..filling };
                        let filled = template::expand(std::slice::from_ref(pattern), entries, &plain)?;
                        template::typed_path("", &self.dir).join(filled.first().ok_or("no working directory")?)
                    }
                    None => self.dir.clone(),
                };
                Ok(Program { argv, dir })
            })
            .collect()
    }

    fn external(
        &mut self,
        verb: &Verb,
        external: &External,
        values: &[(String, String)],
        parsed: &Line,
    ) -> Result<Effect, String> {
        let targets = self.targets(parsed)?;
        Self::check_kind(verb, &targets)?;
        if external.parent_shell && !self.outcmd {
            return Err(format!("{} needs the `fm` shell function", verb.name));
        }
        let mut programs = self.programs(external, &verb.args(), values, &targets)?;
        if external.parent_shell {
            let mut shell = Vec::new();
            for program in &programs {
                shell.extend_from_slice(program.argv.first().map(|a| a.as_bytes()).unwrap_or_default());
                shell.push(b'\n');
            }
            return Ok(Effect::Quit(Exit { shell, ..Exit::default() }));
        }
        programs.retain(|p| !p.argv.is_empty());
        self.set_line("");
        Ok(if external.leave { Effect::Quit(Exit { run: programs, ..Exit::default() }) } else { Effect::Run(programs) })
    }

    fn confirm_removal(&self, targets: Vec<PathBuf>) -> Confirm {
        let line = |path: &PathBuf| {
            let meta = fs::symlink_metadata(path);
            let mut line = match path.strip_prefix(&self.dir) {
                Ok(inside) => printable(inside.as_os_str()),
                Err(_) => printable(path.as_os_str()),
            };
            if meta.as_ref().is_ok_and(|m| m.is_dir()) {
                line.push_str("/  and everything in it");
            } else if meta.is_ok_and(|m| m.is_symlink()) {
                line.push_str("  (the link, not what it leads to)");
            }
            if self.dir.starts_with(path) {
                line.push_str(" (you are inside it)");
            }
            line
        };
        Confirm {
            question: format!("Delete {} for good?", plural(targets.len(), "entry")),
            lines: targets.iter().map(line).collect(),
            op: Op::Remove(targets),
        }
    }

    // --- the operations

    /// Carry out an operation. What fails is told and left marked; the rest is done.
    pub fn perform(&mut self, op: Op, cancel: ops::Cancel) -> Effect {
        let mut done: Vec<PathBuf> = Vec::new();
        let mut made: Option<PathBuf> = None;
        let mut failed: Vec<String> = Vec::new();
        let mut then = Effect::Line { cursor: 0 };
        let mut record = |path: &Path, result: std::io::Result<()>| match result {
            Ok(()) => {
                done.push(path.to_path_buf());
                true
            }
            Err(e) => {
                failed.push(format!("{}: {e}", name_of(path)));
                false
            }
        };
        let (verb, gone) = match &op {
            Op::Copy { pairs, make } | Op::Move { pairs, make } => {
                let moving = matches!(op, Op::Move { .. });
                let ready = make.as_ref().map_or(Ok(()), |dir| ops::create_dir(dir));
                for (from, to) in pairs {
                    let result = match &ready {
                        Err(e) => Err(std::io::Error::new(e.kind(), e.to_string())),
                        Ok(()) if moving => ops::move_to(from, to, cancel),
                        Ok(()) => ops::copy(from, to, cancel),
                    };
                    if record(from, result) && made.is_none() {
                        made = Some(to.clone());
                    }
                }
                (if moving { "moved" } else { "copied" }, moving)
            }
            Op::Trash(paths) => {
                for path in paths {
                    record(path, ops::trash(path, self.home.as_deref()));
                }
                ("trashed", true)
            }
            Op::Remove(paths) => {
                for path in paths {
                    let result = if cancel() {
                        Err(std::io::Error::other("cancelled"))
                    } else {
                        ops::remove(path, self.home.as_deref())
                    };
                    record(path, result);
                }
                ("deleted", true)
            }
            Op::Rename { path, name } => {
                match ops::rename(path, name) {
                    Ok(to) => {
                        if let Some(mark) = self.marks.iter_mut().find(|m| *m == path) {
                            *mark = to.clone();
                        }
                        done.push(path.clone());
                        made = Some(to);
                    }
                    Err(e) => failed.push(format!("{}: {e}", name_of(path))),
                }
                ("renamed", false)
            }
            Op::Create { path, edit } => {
                if record(path, ops::create_file(path)) {
                    made = Some(path.clone());
                    let editor = match self.config.verbs.find("edit") {
                        Found::Verb(Verb { action: Action::External(external), .. }) if *edit => Some(external.clone()),
                        _ => None,
                    };
                    if let Some(editor) = editor
                        && let Ok(programs) = self.programs(&editor, &[], &[], std::slice::from_ref(path))
                    {
                        then = Effect::Run(programs);
                    }
                }
                ("made", false)
            }
            Op::Mkdir(path) => {
                if record(path, ops::create_dir(path)) {
                    made = Some(path.clone());
                }
                ("made", false)
            }
        };
        if !matches!(op, Op::Rename { .. } | Op::Create { .. } | Op::Mkdir(_)) {
            self.marks.retain(|m| !done.iter().any(|d| if gone { m.starts_with(d) } else { m == d }));
        }
        if done.is_empty() {
            // Nothing happened: the line stays, to be put right.
            then = Effect::None;
        } else {
            self.set_line("");
        }
        self.refresh();
        if let Some(path) = made {
            // What was made deeper down is shown by the directory that leads to it.
            let near = path.ancestors().find(|p| p.parent() == Some(self.dir.as_path()));
            self.highlight(near.unwrap_or(&path));
        }
        match failed.as_slice() {
            [] => self.info(match done.as_slice() {
                [one] => format!("{verb} {}", name_of(one)),
                many => format!("{verb} {}", plural(many.len(), "entry")),
            }),
            [only] if done.is_empty() => self.status = Status::Error(only.clone()),
            [first, ..] => {
                self.status = Status::Error(format!("{} {verb}, {} failed: {first}", done.len(), failed.len()));
            }
        }
        then
    }

    // --- the line under the list

    fn names(paths: &[PathBuf]) -> String {
        let mut names: Vec<String> = paths.iter().take(8).map(|p| name_of(p)).collect();
        if paths.len() > names.len() {
            names.push("…".into());
        }
        names.join(", ")
    }

    /// What happened, or else what Enter will do with the line as it is.
    pub fn status(&self) -> Status {
        if self.status != Status::Empty {
            return self.status.clone();
        }
        let parsed = line::parse(&self.line);
        let count = |paths: &[PathBuf]| format!("{}: {}", plural(paths.len(), "entry"), Self::names(paths));
        let Some(invocation) = &parsed.verb else {
            return match self.labelled(&parsed) {
                Ok(Some(paths)) => Status::Info(format!("Enter marks {}", count(&paths))),
                Ok(None) => Status::Empty,
                Err(e) => Status::Error(e),
            };
        };
        let verbs = &self.config.verbs;
        if invocation.name.is_empty() {
            let names: Vec<&str> = verbs.all().map(|v| v.name.as_str()).collect();
            return Status::Info(names.join(" "));
        }
        let verb = match verbs.find(&invocation.name) {
            Found::Verb(verb) => verb,
            Found::Several(names) => return Status::Info(names.join(" ")),
            Found::None => return Status::Error(format!("no verb `{}`", invocation.name)),
        };
        let args = invocation.args.as_deref().unwrap_or_default();
        if let Err(usage) = verb.parse_args(args) {
            return Status::Info(format!("{usage}   {}", verb.description));
        }
        use Builtin::*;
        let takes = match verb.action {
            Action::External(_) => self.targets(&parsed),
            Action::Builtin(Open | Rename | Move | Copy | Trash | Remove | PrintPath) => self.targets(&parsed),
            Action::Builtin(Mark | Unmark | ToggleMark) => self.pointed(&parsed),
            Action::Builtin(_) => return Status::Info(format!("{}: {}", verb.name, verb.description)),
        };
        match takes {
            Ok(paths) if paths.is_empty() => Status::Info(verb.name.clone()),
            Ok(paths) => Status::Info(format!("{} {}", verb.name, count(&paths))),
            Err(e) => Status::Error(e),
        }
    }

    // --- completion

    /// Complete the verb or a path at the end of the line as far as there is one way; say the ways if more.
    pub fn complete(&mut self) -> bool {
        let parsed = line::parse(&self.line);
        let Some(invocation) = parsed.verb else { return false };
        let (typed, ways): (String, Vec<String>) = match &invocation.args {
            None => {
                let names = self.config.verbs.all().map(|v| &v.name);
                let ways = names.filter(|n| n.starts_with(&invocation.name)).cloned().collect();
                (invocation.name.clone(), ways)
            }
            Some(args) => {
                let (parent, start) = match args.rfind('/') {
                    Some(at) => args.split_at(at + 1),
                    None => ("", args.as_str()),
                };
                let dir = template::typed_path(parent, &self.dir);
                let entries = listing::read(&dir).unwrap_or_default();
                let mut ways: Vec<String> = entries
                    .into_iter()
                    .filter_map(|e| {
                        let dir = if e.is_dir() { "/" } else { "" };
                        Some(format!("{}{dir}", e.name.into_string().ok()?))
                    })
                    .filter(|n| n.starts_with(start))
                    .collect();
                ways.sort();
                (start.to_owned(), ways)
            }
        };
        let Some(first) = ways.first() else { return true };
        let shared = ways.iter().fold(first.len(), |n, way| {
            let same = first.chars().zip(way.chars()).take_while(|(a, b)| a == b);
            n.min(same.map(|(a, _)| a.len_utf8()).sum())
        });
        let mut added = first[typed.len().min(shared)..shared].to_owned();
        if invocation.args.is_none() && ways.len() == 1 {
            let takes = self.config.verbs.all().any(|v| v.name == ways[0] && !v.usage.is_empty());
            if takes {
                added.push(' ');
            }
        }
        if added.is_empty() && ways.len() > 1 {
            self.info(ways.iter().map(|w| printable(w.as_ref())).collect::<Vec<_>>().join("  "));
        } else {
            let text = format!("{}{added}", self.line);
            self.set_line(&text);
        }
        true
    }
}

/// The shell's `$PWD` (which may lead through links) if it names the directory we are in.
pub fn logical_dir(physical: PathBuf, pwd: Option<OsString>) -> PathBuf {
    let logical = pwd.map(PathBuf::from).filter(|p| p.is_absolute());
    match logical {
        Some(p) if fs::canonicalize(&p).ok() == fs::canonicalize(&physical).ok() => p,
        _ => physical,
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
