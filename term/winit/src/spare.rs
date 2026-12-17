//! The server's shell in waiting: started before anyone asks, so a plain new window has its prompt
//! at once. It stands for a window asked for from the home directory with no command; anything that
//! would have made that shell different gets a fresh one instead.

use std::{collections::BTreeMap, env, ffi::OsString, fs, path::PathBuf, time::SystemTime};

use crate::{daemon::Launch, session::Session};

/// Variables that differ from one asking to the next and mean nothing to a new shell.
const PASSING: [&str; 6] = ["_", "OLDPWD", "PWD", "SHLVL", "XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];
/// What each shell's files say about it: the size and time of every file it reads as it starts.
/// A shell not known has none, so only the environment tells its launches apart.
type Stamp = Vec<Option<(SystemTime, u64)>>;

pub struct Spare {
    pub id: u64,
    pub session: Session,
    launch: Launch,
    stamp: Stamp,
}

impl Spare {
    pub fn new(id: u64, session: Session, launch: Launch, stamp: Stamp) -> Self {
        Self { id, session, launch, stamp }
    }

    /// Whether this is the shell that `launch` would start now.
    pub fn serves(&self, launch: &Launch) -> bool {
        alike(&self.launch, launch) && !self.stale()
    }

    pub fn stale(&self) -> bool {
        stamp(&self.launch) != self.stamp
    }
}

/// The plain window of this process's own environment, until a client has shown its own.
pub fn first() -> Launch {
    Launch { command: Vec::new(), cwd: home(), env: Some(env::vars_os().collect()) }
}

/// Whether the next spare should be like this one: a shell in the home directory.
pub fn is_plain(launch: &Launch) -> bool {
    launch.command.is_empty() && launch.cwd.is_some() && launch.cwd == home()
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn variables(launch: &Launch) -> BTreeMap<&OsString, &OsString> {
    let all = launch.env.iter().flatten();
    all.filter(|(name, _)| !PASSING.iter().any(|p| name == p)).map(|(name, value)| (name, value)).collect()
}

fn alike(a: &Launch, b: &Launch) -> bool {
    a.command.is_empty() && b.command.is_empty() && a.cwd == b.cwd && variables(a) == variables(b)
}

/// The files the launch's shell reads as it starts (and its history), where its environment puts them.
fn read_at_start(launch: &Launch) -> Vec<PathBuf> {
    let variables = variables(launch);
    let find = |name: &str| variables.get(&OsString::from(name)).map(|value| PathBuf::from(value.as_os_str()));
    let home = find("HOME");
    let shell = find("SHELL").or_else(|| env::var_os("SHELL").map(PathBuf::from));
    let name = shell.as_ref().and_then(|path| path.file_name()).and_then(|name| name.to_str());
    let in_dir = |dir: Option<PathBuf>, names: &[&str]| -> Vec<PathBuf> {
        dir.map(|dir| names.iter().map(|name| dir.join(name)).collect()).unwrap_or_default()
    };
    let under = |variable: &str, default: &str| {
        find(variable).or_else(|| home.as_ref().map(|home| home.join(default))).map(|dir| dir.join("fish"))
    };
    match name {
        Some("zsh") => in_dir(find("ZDOTDIR").or(home), &[".zshenv", ".zprofile", ".zshrc", ".zsh_history"]),
        Some("bash") => in_dir(home, &[".bash_profile", ".bash_login", ".profile", ".bashrc", ".bash_history"]),
        Some("fish") => {
            let mut files = in_dir(under("XDG_CONFIG_HOME", ".config"), &["config.fish"]);
            files.extend(in_dir(under("XDG_DATA_HOME", ".local/share"), &["fish_history"]));
            files
        }
        Some("sh" | "dash" | "ash") => in_dir(home, &[".profile"]),
        _ => Vec::new(),
    }
}

pub fn stamp(launch: &Launch) -> Stamp {
    read_at_start(launch)
        .into_iter()
        .map(|path| {
            let file = fs::metadata(path).ok()?;
            Some((file.modified().ok()?, file.len()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(env: &[(&str, &str)]) -> Launch {
        let env = env.iter().map(|&(a, b)| (a.into(), b.into())).collect();
        Launch { command: Vec::new(), cwd: Some("/home/a".into()), env: Some(env) }
    }

    #[test]
    fn only_what_a_shell_would_notice_tells_launches_apart() {
        let one = launch(&[("A", "1"), ("SHLVL", "1")]);
        assert!(alike(&one, &launch(&[("SHLVL", "3"), ("_", "x"), ("A", "1")])));
        assert!(!alike(&one, &launch(&[("A", "2")])));
        assert!(!alike(&one, &launch(&[("A", "1"), ("VIRTUAL_ENV", "/v")])));
        assert!(!alike(&one, &Launch { cwd: Some("/tmp".into()), ..launch(&[("A", "1")]) }));
        assert!(!alike(&one, &Launch { command: vec!["top".into()], ..launch(&[("A", "1")]) }));
    }

    #[test]
    fn the_files_watched_are_the_shells() {
        let files = |env: &[(&str, &str)]| read_at_start(&launch(env));
        assert_eq!(files(&[("SHELL", "/bin/zsh"), ("HOME", "/h"), ("ZDOTDIR", "/z")])[2], PathBuf::from("/z/.zshrc"));
        assert_eq!(files(&[("SHELL", "/usr/bin/bash"), ("HOME", "/h")])[3], PathBuf::from("/h/.bashrc"));
        assert_eq!(files(&[("SHELL", "/bin/fish"), ("HOME", "/h")])[0], PathBuf::from("/h/.config/fish/config.fish"));
        assert!(files(&[("SHELL", "/bin/nu"), ("HOME", "/h")]).is_empty());
    }
}
