//! The server's shell in waiting: started before anyone asks, so a plain new window has its prompt
//! at once. It stands for a window asked for from the home directory with no command; anything that
//! would have made that shell different gets a fresh one instead.

use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{daemon::Launch, session::Session};

/// Variables that differ from one asking to the next and mean nothing to a new shell.
const PASSING: [&str; 6] = ["_", "OLDPWD", "PWD", "SHLVL", "XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];
/// What a shell reads as it starts, so one started before a change is out of date.
const READ_AT_START: [&str; 4] = [".zshenv", ".zprofile", ".zshrc", ".zsh_history"];

type Stamp = [Option<(SystemTime, u64)>; READ_AT_START.len()];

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

/// The files of zsh, where its environment puts them.
pub fn stamp(launch: &Launch) -> Stamp {
    let variables = variables(launch);
    let find = |name: &str| variables.get(&OsString::from(name)).map(|value| Path::new(value.as_os_str()));
    let directory = find("ZDOTDIR").or_else(|| find("HOME"));
    READ_AT_START.map(|name| {
        let file = fs::metadata(directory?.join(name)).ok()?;
        Some((file.modified().ok()?, file.len()))
    })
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
}
