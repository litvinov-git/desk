//! How often each application has been launched from the hub, for the "used" order. Kept between runs.

use std::{collections::HashMap, env, fs, path::PathBuf};

/// The launches by the desktop file's name. The default has no file and keeps nothing.
#[derive(Default)]
pub struct Usage {
    file: Option<PathBuf>,
    counts: HashMap<String, u32>,
}

impl Usage {
    /// What is kept in `$XDG_STATE_HOME/hub/launches`.
    pub fn load() -> Self {
        let state = env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        let state = state.or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
        Self::at(state.map(|s| s.join("hub/launches")))
    }

    fn at(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
        Self { file, counts: parse(&text) }
    }

    /// How often the application `id` has been launched.
    pub fn count(&self, id: &str) -> u32 {
        self.counts.get(id).copied().unwrap_or(0)
    }

    /// Counts a launch and saves. The file is replaced whole, so a hub that dies leaves the old one.
    pub fn launched(&mut self, id: &str) {
        // The mini hub counts its own launches in the same file.
        if self.file.is_some() {
            *self = Self::at(self.file.take());
        }
        let count = self.counts.entry(id.to_string()).or_default();
        *count = count.saturating_add(1);
        let Some(file) = &self.file else { return };
        let text: String = self.counts.iter().map(|(id, n)| format!("{n}\t{id}\n")).collect();
        let new = file.with_extension("new");
        let saved = file.parent().map_or(Ok(()), fs::create_dir_all);
        if let Err(err) = saved.and_then(|()| fs::write(&new, text)).and_then(|()| fs::rename(&new, file)) {
            eprintln!("hub: could not save the launches: {err}");
        }
    }
}

/// Lines of a count, a tab and an id; others are skipped.
fn parse(text: &str) -> HashMap<String, u32> {
    let line = |l: &str| l.split_once('\t').and_then(|(n, id)| Some((id.to_string(), n.parse().ok()?)));
    text.lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_are_counted_and_kept() {
        let dir = env::temp_dir().join(format!("hub-usage-{}", std::process::id()));
        let file = dir.join("hub/launches");
        let mut usage = Usage::at(Some(file.clone()));
        for id in ["rio", "firefox", "rio"] {
            usage.launched(id);
        }
        let again = Usage::at(Some(file));
        assert_eq!([again.count("rio"), again.count("firefox"), again.count("mpv")], [2, 1, 0]);
        assert_eq!(parse("x\ty\nnonsense\n3\ta b\n"), HashMap::from([("a b".into(), 3)]));
        fs::remove_dir_all(dir).unwrap();
    }
}
