//! `~/.config/desk/files.toml`. Verbs are written with broot's names (`invocation`, `external` or `execution`,
//! `shortcut`, `key`, `leave_broot`, `working_dir`, …), so a `verbs.hjson` carries over line by line.

use std::path::PathBuf;

use serde::Deserialize;

use crate::{
    key::Key,
    listing::SortKey,
    template,
    verb::{Action, ApplyTo, Builtin, External, Verb, Verbs},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct File {
    /// The program Enter opens a file with.
    opener: String,
    sort: SortKey,
    verbs: Vec<Entry>,
}

impl Default for File {
    fn default() -> Self {
        Self { opener: "xdg-open".into(), sort: SortKey::Name, verbs: Vec::new() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Command {
    Line(String),
    Words(Vec<String>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    invocation: Option<String>,
    #[serde(alias = "execution")]
    external: Option<Command>,
    internal: Option<String>,
    shortcut: Option<String>,
    key: Option<String>,
    #[serde(default)]
    keys: Vec<String>,
    description: Option<String>,
    #[serde(alias = "leave")]
    leave_broot: Option<bool>,
    #[serde(alias = "parent_shell")]
    run_in_parent_shell: Option<bool>,
    working_dir: Option<String>,
    set_working_dir: Option<bool>,
    auto_exec: Option<bool>,
    #[serde(default)]
    apply_to: ApplyTo,
}

#[derive(Debug)]
pub struct Config {
    pub opener: Vec<String>,
    pub sort: SortKey,
    pub verbs: Verbs,
}

impl Default for Config {
    fn default() -> Self {
        Self { opener: vec!["xdg-open".into()], sort: SortKey::Name, verbs: Verbs::new(Vec::new()) }
    }
}

/// `$XDG_CONFIG_HOME/desk/files.toml`, or under `~/.config`.
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("desk/files.toml"))
}

fn verb(entry: Entry, builtin: &Verbs) -> Result<Verb, String> {
    let invocation = entry.invocation.unwrap_or_default();
    let (name, usage) = invocation.trim().split_once(' ').unwrap_or((invocation.trim(), ""));
    let usage = usage.trim().to_owned();
    let mut keys = Vec::new();
    for key in entry.key.iter().chain(&entry.keys) {
        let key = Key::parse(key)?;
        if key.reserved() {
            return Err(format!("`{}` types or is needed by the input line", key.name()));
        }
        keys.push(key);
    }
    // `execution = ":focus"` is broot's other way to write `internal`.
    let (external, internal) = match (entry.external, entry.internal) {
        (Some(Command::Line(line)), None) if line.starts_with(':') => (None, Some(line)),
        both => both,
    };
    let mut verb = match (external, internal) {
        (Some(command), None) => {
            if name.is_empty() {
                return Err("a verb with a command needs an `invocation`".into());
            }
            let parent_shell = entry.run_in_parent_shell.unwrap_or(false);
            // A command for the shell stays one line, for the shell to read.
            let command = match command {
                Command::Line(line) if parent_shell => vec![line],
                Command::Line(line) => template::words(&line)?,
                Command::Words(words) if parent_shell => vec![words.join(" ")],
                Command::Words(words) => words,
            };
            if command.iter().all(|w| w.is_empty()) {
                return Err("an empty command".into());
            }
            let mut verb = Verb {
                name: name.to_owned(),
                shortcut: None,
                alias: None,
                keys: Vec::new(),
                usage,
                action: Action::Builtin(Builtin::Help),
                auto_exec: true,
                apply_to: ApplyTo::Any,
                description: command.join(" "),
            };
            template::check(&command, &verb.args())?;
            if parent_shell {
                template::check_shell(&command[0])?;
            }
            let working_dir = match entry.set_working_dir {
                Some(false) => None,
                Some(true) => entry.working_dir.or_else(|| Some("{directory}".into())),
                None => entry.working_dir,
            };
            if let Some(dir) = &working_dir {
                template::check(std::slice::from_ref(dir), &verb.args())?;
            }
            let leave = parent_shell || entry.leave_broot.unwrap_or(true);
            if parent_shell && entry.leave_broot == Some(false) {
                return Err("`run_in_parent_shell` quits: not with `leave_broot = false`".into());
            }
            verb.action = Action::External(External { command, leave, parent_shell, working_dir });
            verb
        }
        // Another name or key for a built-in verb.
        (None, Some(internal)) => {
            let target = internal.trim_start_matches([':', ' ']);
            let mut verb = builtin
                .all()
                .find(|v| v.name == target || v.shortcut.as_deref() == Some(target))
                .ok_or_else(|| format!("no built-in verb `{target}`"))?
                .clone();
            verb.keys.clear();
            if !name.is_empty() {
                verb.name = name.to_owned();
                verb.shortcut = None;
                verb.alias = None;
            }
            verb
        }
        _ => return Err("a verb has `external` (or `execution`) or `internal`".into()),
    };
    verb.keys.extend(keys);
    verb.shortcut = entry.shortcut.or(verb.shortcut);
    verb.auto_exec = entry.auto_exec.unwrap_or(verb.auto_exec);
    if entry.apply_to != ApplyTo::Any {
        verb.apply_to = entry.apply_to;
    }
    if let Some(description) = entry.description {
        verb.description = description;
    }
    Ok(verb)
}

pub fn parse(text: &str) -> Result<Config, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let builtin = Verbs::new(Vec::new());
    let mut user = Vec::new();
    for (i, entry) in file.verbs.into_iter().enumerate() {
        user.push(verb(entry, &builtin).map_err(|e| format!("verb {}: {e}", i + 1))?);
    }
    let opener = template::words(&file.opener)?;
    if opener.is_empty() {
        return Err("an empty `opener`".into());
    }
    Ok(Config { opener, sort: file.sort, verbs: Verbs::new(user) })
}

/// Read the file; one that is not there means the defaults.
pub fn load(path: Option<&std::path::Path>) -> Result<Config, String> {
    let named = path.is_some();
    let Some(path) = path.map(PathBuf::from).or_else(default_path) else { return Ok(Config::default()) };
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if !named && e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verb::Found;

    #[test]
    fn the_shipped_example_loads() {
        let config = parse(include_str!("../../resources/files.toml")).unwrap();
        for name in ["zip", "create", "git_diff", "gd", "backup"] {
            assert!(matches!(config.verbs.find(name), Found::Verb(_)), "{name}");
        }
        let backup = config.verbs.by_key(Key::parse("ctrl-b").unwrap()).unwrap();
        assert!(!backup.auto_exec);
    }

    #[test]
    fn mistakes_are_said() {
        for bad in [
            "[[verbs]]\ninvocation = 'x'",
            "[[verbs]]\ninvocation = 'x'\nexternal = 'y {nope}'",
            "[[verbs]]\ninvocation = 'x'\nexternal = 'y'\nkey = 'x'",
            "[[verbs]]\ninvocation = 'x'\ninternal = ':nope'",
            "[[verbs]]\nexternal = 'y'",
            "nope = 1",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let config = parse("[[verbs]]\nkey = 'ctrl-h'\ninternal = ':parent'").unwrap();
        assert_eq!(config.verbs.by_key(Key::parse("ctrl-h").unwrap()).unwrap().name, "parent");
    }
}
