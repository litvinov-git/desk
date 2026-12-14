//! What several of the desktop's programs need of the system, with no UI and no toolkit: the user's directories (the XDG
//! base directory specification) and the local time.

use std::{
    env,
    ffi::{CStr, OsString},
    path::PathBuf,
};

/// `$HOME`.
pub fn home() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

/// `$XDG_CONFIG_HOME`, else `~/.config`.
pub fn config_home() -> Option<PathBuf> {
    set_or(env::var_os("XDG_CONFIG_HOME"), home, ".config")
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    set_or(env::var_os("XDG_DATA_HOME"), home, ".local/share")
}

/// `$XDG_STATE_HOME`, else `~/.local/state`.
pub fn state_home() -> Option<PathBuf> {
    set_or(env::var_os("XDG_STATE_HOME"), home, ".local/state")
}

/// `$XDG_CACHE_HOME`, else `~/.cache`.
pub fn cache_home() -> Option<PathBuf> {
    set_or(env::var_os("XDG_CACHE_HOME"), home, ".cache")
}

/// `$XDG_DATA_DIRS`, else the usual two: where the system's data is, the first first.
pub fn data_dirs() -> Vec<PathBuf> {
    let set = env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty());
    let dirs = set.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    env::split_paths(&dirs).filter(|d| d.is_absolute()).collect()
}

/// `set` if it is an absolute path (the specification says to ignore any other), else `fallback` under the home.
fn set_or(set: Option<OsString>, home: impl FnOnce() -> Option<PathBuf>, fallback: &str) -> Option<PathBuf> {
    set.map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(home()?.join(fallback)))
}

/// The local time now, in `strftime` notation; up to 64 bytes of it.
pub fn local_time(format: &CStr) -> String {
    let mut buffer = [0u8; 64];
    // Safety: `localtime_r` fills the struct it is given, and the buffer's length is passed along with it.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(buffer.as_mut_ptr().cast(), buffer.len(), format.as_ptr(), &local)
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_absolute_variable_is_taken() {
        let dir = |set: &str| set_or(Some(set.into()), || Some("/home/a".into()), ".config");
        assert_eq!(dir("/c"), Some("/c".into()));
        for ignored in ["", "relative"] {
            assert_eq!(dir(ignored), Some("/home/a/.config".into()), "{ignored:?}");
        }
        assert_eq!(set_or(None, || None, ".config"), None);
    }

    #[test]
    fn the_time_is_formatted() {
        assert_eq!(local_time(c"%%:%n").len(), 3);
    }
}
