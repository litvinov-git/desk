//! The verbs: what follows `:` on the input line, and what keys are bound to.

use crate::{key::Key, template};

/// The verbs the program carries out itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Open,
    Focus,
    Parent,
    Back,
    Cd,
    Quit,
    Create,
    Touch,
    Mkdir,
    Rename,
    Move,
    Copy,
    Trash,
    Remove,
    Mark,
    Unmark,
    ToggleMark,
    MarkAll,
    Clear,
    Marks,
    SortName,
    SortDate,
    SortSize,
    SortType,
    Invert,
    Refresh,
    PrintPath,
    Help,
}

/// What an entry must be for a verb to take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyTo {
    #[default]
    Any,
    #[serde(alias = "text_file")]
    File,
    Directory,
}

/// A program a verb runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    pub command: Vec<String>,
    /// Quit, then run.
    pub leave: bool,
    /// Quit, and have the shell run it (needs the shell function).
    pub parent_shell: bool,
    pub working_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Builtin(Builtin),
    External(External),
}

#[derive(Debug, Clone)]
pub struct Verb {
    pub name: String,
    pub shortcut: Option<String>,
    /// broot's name for it, where it differs.
    pub alias: Option<String>,
    pub keys: Vec<Key>,
    /// The arguments as the invocation writes them (`{version}`, `[path]` for an optional one); empty for none.
    pub usage: String,
    pub action: Action,
    /// Run at once when its key is pressed; otherwise the key writes it on the line.
    pub auto_exec: bool,
    pub apply_to: ApplyTo,
    pub description: String,
}

impl Verb {
    /// The names of the arguments it must be given.
    pub fn args(&self) -> Vec<String> {
        let parts = self.usage.split('{').skip(1);
        parts.filter_map(|p| p.split_once('}')).map(|(p, _)| p.split(':').next().unwrap_or(p).to_owned()).collect()
    }

    /// What a key writes after the name, for an argument with a default: `{new:file-name}`.
    pub fn default_flag(&self) -> Option<&str> {
        self.usage.strip_prefix('{')?.strip_suffix('}')?.split_once(':').map(|(_, flag)| flag)
    }

    /// Give the values of the arguments from what was typed, or say what is wanted.
    pub fn parse_args(&self, typed: &str) -> Result<Vec<(String, String)>, String> {
        let wanted = || format!("{} {}", self.name, self.usage);
        if self.usage.starts_with('[') {
            return Ok(vec![("path".into(), typed.to_owned())]);
        }
        let names = self.args();
        if names.is_empty() {
            return if typed.is_empty() { Ok(Vec::new()) } else { Err(format!("{} takes nothing", self.name)) };
        }
        // The text between the places parts what is typed; the last place takes the rest.
        let mut between: Vec<&str> = Vec::new();
        let mut rest = self.usage.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            between.push(before);
            rest = after.split_once('}').map_or("", |(_, tail)| tail);
        }
        between.push(rest);
        let mut typed = typed.strip_prefix(between[0]).ok_or_else(wanted)?;
        typed = typed.strip_suffix(between[names.len()]).ok_or_else(wanted)?;
        let mut values = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let value = if i + 1 == names.len() {
                std::mem::take(&mut typed)
            } else {
                let parting = Some(between[i + 1]).filter(|p| !p.is_empty()).ok_or_else(wanted)?;
                let (value, tail) = typed.split_once(parting).ok_or_else(wanted)?;
                typed = tail;
                value
            };
            if value.is_empty() {
                return Err(wanted());
            }
            values.push((name.clone(), value.to_owned()));
        }
        Ok(values)
    }
}

/// What a typed name leads to.
#[derive(Debug)]
pub enum Found<'a> {
    Verb(&'a Verb),
    /// The names that start so.
    Several(Vec<&'a str>),
    None,
}

/// The verbs, the user's own first: theirs replace the built-in ones of the same name or key.
#[derive(Debug, Clone)]
pub struct Verbs(Vec<Verb>);

impl Verbs {
    pub fn new(mut user: Vec<Verb>) -> Self {
        let mut builtin = builtins();
        for verb in &user {
            for other in &mut builtin {
                other.keys.retain(|k| !verb.keys.contains(k));
            }
        }
        user.append(&mut builtin);
        Self(user)
    }

    /// Every verb, without the ones hidden by an earlier verb of the same name.
    pub fn all(&self) -> impl Iterator<Item = &Verb> {
        self.0.iter().enumerate().filter(|(i, v)| !self.0[..*i].iter().any(|u| u.name == v.name)).map(|(_, v)| v)
    }

    /// A name or a shortcut; else the only name starting so. A verb that destroys wants its whole name.
    pub fn find(&self, typed: &str) -> Found<'_> {
        if typed.is_empty() {
            return Found::None;
        }
        let exact =
            |v: &&Verb| v.name == typed || v.shortcut.as_deref() == Some(typed) || v.alias.as_deref() == Some(typed);
        if let Some(verb) = self.0.iter().find(exact) {
            return Found::Verb(verb);
        }
        let started: Vec<&Verb> = self.all().filter(|v| v.name.starts_with(typed)).collect();
        match started[..] {
            [] => Found::None,
            [verb] if !matches!(verb.action, Action::Builtin(Builtin::Remove | Builtin::Trash)) => Found::Verb(verb),
            _ => Found::Several(started.iter().map(|v| v.name.as_str()).collect()),
        }
    }

    pub fn by_key(&self, key: Key) -> Option<&Verb> {
        self.0.iter().find(|v| v.keys.contains(&key))
    }

    pub fn builtin(&self, builtin: Builtin) -> Option<&Verb> {
        self.0.iter().find(|v| v.action == Action::Builtin(builtin))
    }
}

fn verb(name: &str, shortcut: &str, keys: &[&str], usage: &str, action: Action, description: &str) -> Verb {
    Verb {
        name: name.into(),
        shortcut: (!shortcut.is_empty()).then(|| shortcut.into()),
        alias: None,
        keys: keys.iter().filter_map(|k| Key::parse(k).ok()).collect(),
        usage: usage.into(),
        action,
        auto_exec: true,
        apply_to: ApplyTo::Any,
        description: description.into(),
    }
}

fn program(command: &str, working_dir: Option<&str>) -> Action {
    Action::External(External {
        command: template::words(command).unwrap_or_default(),
        leave: false,
        parent_shell: false,
        working_dir: working_dir.map(Into::into),
    })
}

fn builtins() -> Vec<Verb> {
    use Action::Builtin as B;
    use Builtin::*;
    let also = |alias: &str, mut verb: Verb| {
        verb.alias = Some(alias.into());
        verb
    };
    let mut edit =
        verb("edit", "e", &["ctrl-e"], "", program("$EDITOR {file:space-separated}", None), "edit in $EDITOR");
    edit.apply_to = ApplyTo::File;
    let mut rename = verb("rename", "", &["f2"], "{name:file-name}", B(Rename), "rename the entry");
    rename.auto_exec = false;
    vec![
        verb("open", "o", &[], "", B(Open), "open with the system's program (Enter does this for a file)"),
        edit,
        verb("focus", "f", &[], "[path]", B(Focus), "enter a directory (Enter does this)"),
        verb("parent", "p", &["alt-j"], "", B(Parent), "go to the parent directory"),
        verb("back", "b", &[], "", B(Back), "go to the directory before"),
        verb("cd", "", &[], "[path]", B(Cd), "quit, the shell going to the directory shown (or the path)"),
        verb("quit", "q", &["ctrl-q", "ctrl-c"], "", B(Quit), "quit"),
        verb("create", "c", &[], "{path}", B(Create), "make a file and edit it"),
        verb("touch", "", &[], "{path}", B(Touch), "make an empty file"),
        verb("mkdir", "md", &[], "{path}", B(Mkdir), "make a directory"),
        rename,
        verb("move", "mv", &[], "{to}", B(Move), "move to a directory, or under a new name"),
        verb("copy", "cp", &[], "{to}", B(Copy), "copy to a directory, or under a new name"),
        verb("trash", "", &[], "", B(Trash), "move to the trash"),
        verb("rm", "", &[], "", B(Remove), "delete for good (asks)"),
        also("stage", verb("mark", "m", &[], "", B(Mark), "mark")),
        also("unstage", verb("unmark", "u", &[], "", B(Unmark), "unmark")),
        also(
            "toggle_stage",
            verb("toggle", "", &["ctrl-g", "insert"], "", B(ToggleMark), "mark or unmark the highlighted one"),
        ),
        also("stage_all", verb("all", "", &["ctrl-a"], "", B(MarkAll), "mark everything shown")),
        also("clear_stage", verb("clear", "cls", &[], "", B(Clear), "unmark everything")),
        also(
            "toggle_staging_area",
            verb("marks", "", &[], "", B(Marks), "show what is marked, or the directory again"),
        ),
        verb("sort_by_name", "sn", &[], "", B(SortName), "sort by name"),
        verb("sort_by_date", "sd", &[], "", B(SortDate), "sort by date, newest first"),
        verb("sort_by_size", "ss", &[], "", B(SortSize), "sort by size, biggest first"),
        verb("sort_by_type", "st", &[], "", B(SortType), "sort directories first"),
        verb("invert", "i", &[], "", B(Invert), "reverse the order"),
        verb("refresh", "", &["f5"], "", B(Refresh), "read the directory again"),
        verb("print_path", "pp", &[], "", B(PrintPath), "quit and print the paths"),
        verb("help", "?", &["f1"], "", B(Help), "keys and verbs"),
        verb("terminal", "", &["ctrl-t"], "", program("$SHELL", Some("{root}")), "a shell here; exit comes back"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_prefixes_and_keys() {
        let verbs = Verbs::new(Vec::new());
        let name = |typed| match verbs.find(typed) {
            Found::Verb(v) => v.name.clone(),
            Found::Several(names) => names.join(" "),
            Found::None => String::new(),
        };
        assert_eq!(name("mv"), "move");
        assert_eq!(name("stage"), "mark");
        assert_eq!(name("ren"), "rename");
        assert_eq!(name("rm"), "rm");
        assert_eq!(name("tras"), "trash");
        assert_eq!(name("sort_"), "sort_by_name sort_by_date sort_by_size sort_by_type");
        assert_eq!(name("zz"), "");
        assert_eq!(verbs.by_key(Key::parse("ctrl-e").unwrap()).unwrap().name, "edit");
        for verb in verbs.all() {
            assert!(verb.keys.iter().all(|k| !k.reserved()), "{}", verb.name);
        }
    }

    #[test]
    fn a_users_verb_replaces_a_builtin() {
        let mine = verb("edit", "e", &["ctrl-g"], "", program("nano {file}", None), "");
        let verbs = Verbs::new(vec![mine]);
        assert_eq!(verbs.all().filter(|v| v.name == "edit").count(), 1);
        assert_eq!(verbs.by_key(Key::parse("ctrl-g").unwrap()).unwrap().name, "edit");
    }

    #[test]
    fn arguments() {
        let v = |usage| verb("v", "", &[], usage, Action::Builtin(Builtin::Copy), "");
        assert_eq!(v("{to}").parse_args("a b").unwrap(), [("to".into(), "a b".into())]);
        assert!(v("{to}").parse_args("").is_err());
        assert!(v("").parse_args("x").is_err());
        assert_eq!(v("{a} to {b}").parse_args("x to y to z").unwrap()[1].1, "y to z");
        assert!(v("{a} to {b}").parse_args("x").is_err());
        assert_eq!(v("{new:file-name}").args(), ["new"]);
        assert_eq!(v("{new:file-name}").default_flag(), Some("file-name"));
    }
}
