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

mod marks;
mod navigate;
mod perform;
mod verbs;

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
            home: base::home(),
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
