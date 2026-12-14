//! One directory as a list of entries, hidden ones included, and their order.

use std::{
    cmp::Ordering,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// What an entry is. A link is told apart from what it leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A symbolic link to a directory.
    DirLink,
    /// A symbolic link to anything else.
    FileLink,
    /// A symbolic link leading nowhere.
    BrokenLink,
    /// A pipe, socket or device.
    Other,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: OsString,
    pub kind: Kind,
    /// Where a link points, as written in it.
    pub target: Option<PathBuf>,
    /// Bytes of a file; directories are not summed and have 0.
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub executable: bool,
}

impl Entry {
    /// The entry at `path`, without following it if it is a link (except to tell what it leads to).
    pub fn at(path: PathBuf) -> io::Result<Self> {
        let meta = fs::symlink_metadata(&path)?;
        let file_type = meta.file_type();
        let (kind, target) = if file_type.is_symlink() {
            let kind = match fs::metadata(&path) {
                Ok(to) if to.is_dir() => Kind::DirLink,
                Ok(_) => Kind::FileLink,
                Err(_) => Kind::BrokenLink,
            };
            (kind, fs::read_link(&path).ok())
        } else if file_type.is_dir() {
            (Kind::Dir, None)
        } else if file_type.is_file() {
            (Kind::File, None)
        } else {
            (Kind::Other, None)
        };
        let name = path.file_name().map_or_else(|| path.as_os_str().to_owned(), OsStr::to_owned);
        Ok(Self {
            name,
            kind,
            target,
            size: if kind == Kind::Dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            executable: kind == Kind::File && meta.permissions().mode() & 0o111 != 0,
            path,
        })
    }

    /// Whether it can be entered.
    pub fn is_dir(&self) -> bool {
        matches!(self.kind, Kind::Dir | Kind::DirLink)
    }
}

/// A name or path as it may be written to a screen: what is not UTF-8 becomes `�`, control characters and the
/// characters that reorder text become `?`, so a file name can neither drive the terminal nor mislead.
pub fn printable(s: &OsStr) -> String {
    s.to_string_lossy()
        .chars()
        .map(|c| match c {
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' => '?',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// The entries of `dir`, in no order. One that vanishes while being read is left out.
pub fn read(dir: &Path) -> io::Result<Vec<Entry>> {
    Ok(fs::read_dir(dir)?.filter_map(|e| Entry::at(e.ok()?.path()).ok()).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    /// Alphabetical, capitals or not.
    #[default]
    Name,
    /// Newest first.
    Date,
    /// Biggest first; directories, which have no size, after the files.
    Size,
    /// Directories first.
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sort {
    pub key: SortKey,
    pub inverted: bool,
}

fn by_name(a: &Entry, b: &Entry) -> Ordering {
    let small = |e: &Entry| e.name.to_string_lossy().to_lowercase();
    small(a).cmp(&small(b)).then_with(|| a.path.cmp(&b.path))
}

pub fn sort(entries: &mut [Entry], sort: Sort) {
    entries.sort_by(|a, b| {
        let order = match sort.key {
            SortKey::Name => Ordering::Equal,
            SortKey::Date => b.modified.cmp(&a.modified),
            SortKey::Size => a.is_dir().cmp(&b.is_dir()).then(b.size.cmp(&a.size)),
            SortKey::Type => b.is_dir().cmp(&a.is_dir()),
        }
        .then_with(|| by_name(a, b));
        if sort.inverted { order.reverse() } else { order }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn hidden_links_and_odd_names_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        fs::write(at(".hidden"), "x").unwrap();
        fs::write(at("B"), "xx").unwrap();
        fs::create_dir(at("a")).unwrap();
        std::os::unix::fs::symlink("a", at("link")).unwrap();
        std::os::unix::fs::symlink("nowhere", at("lost")).unwrap();
        fs::write(dir.path().join(OsStr::from_bytes(b"z\xff\x1b[2J")), "").unwrap();
        let mut entries = read(dir.path()).unwrap();
        sort(&mut entries, Sort::default());
        let names: Vec<String> = entries.iter().map(|e| printable(&e.name)).collect();
        assert_eq!(names, [".hidden", "a", "B", "link", "lost", "z\u{fffd}?[2J"]);
        assert_eq!(entries[3].kind, Kind::DirLink);
        assert_eq!(entries[4].kind, Kind::BrokenLink);
        sort(&mut entries, Sort { key: SortKey::Type, inverted: false });
        assert!(entries[0].is_dir() && entries[1].is_dir() && !entries[2].is_dir());
    }
}
