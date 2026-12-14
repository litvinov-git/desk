//! The file operations. Nothing here overwrites: a destination that exists is an error. A link is copied, moved,
//! trashed and removed as itself, never followed. A copy (also a move to another file system) is built under a
//! temporary name beside its destination and renamed into place, so a destination is whole or not there.

use std::{
    ffi::OsString,
    fs::{self, File, FileTimes, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use rustix::fs::{CWD, RenameFlags, renameat_with};

/// Asked between the pieces of a long operation; `true` stops it.
pub type Cancel<'a> = &'a mut dyn FnMut() -> bool;

fn error(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Rename without replacing anything.
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // A file system without the flag: look, then rename.
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS | rustix::io::Errno::NOTSUP) if !exists(to) => {
            // A directory moved into itself also answers INVAL; rename says it again.
            fs::rename(from, to)
        }
        Err(rustix::io::Errno::INVAL) => Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        Err(e) => Err(e.into()),
    }
}

/// Refuse to put a directory inside itself (`to`'s own directory must exist).
pub fn not_into_itself(from: &Path, to: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(from)?.is_dir() {
        return Ok(());
    }
    let parent = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if fs::canonicalize(parent)?.starts_with(fs::canonicalize(from)?) {
        return Err(error("a directory cannot go into itself"));
    }
    Ok(())
}

fn check_destination(from: &Path, to: &Path) -> io::Result<()> {
    if exists(to) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} exists already", to.display())));
    }
    not_into_itself(from, to)
}

/// The permissions a copy keeps: not set-uid or set-gid, which under a new owner would grant what nobody gave.
fn kept(meta: &fs::Metadata) -> fs::Permissions {
    fs::Permissions::from_mode(meta.permissions().mode() & 0o1777)
}

/// Copy the tree at `from` to `to`, which does not exist.
fn copy_tree(from: &Path, to: &Path, cancel: Cancel) -> io::Result<()> {
    if cancel() {
        return Err(error("cancelled"));
    }
    let meta = fs::symlink_metadata(from)?;
    let file_type = meta.file_type();
    let times = |modified: io::Result<_>| modified.map(|m| FileTimes::new().set_modified(m)).unwrap_or_default();
    if file_type.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if file_type.is_dir() {
        // Private until it has its own permissions.
        fs::DirBuilder::new().mode(0o700).create(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), cancel)?;
        }
        // Set last: a directory that may not be written to is filled first.
        let _ = File::open(to)?.set_times(times(meta.modified()));
        fs::set_permissions(to, kept(&meta))
    } else if file_type.is_file() {
        let mut source = File::open(from)?;
        let mut target = OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?;
        let mut buf = vec![0; 1 << 20];
        loop {
            if cancel() {
                return Err(error("cancelled"));
            }
            match source.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => target.write_all(&buf[..n])?,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        let _ = target.set_times(times(meta.modified()));
        target.set_permissions(kept(&meta))
    } else {
        Err(error(format!("{} is a pipe, socket or device and cannot be copied", from.display())))
    }
}

/// Remove a half-made copy of ours, read-only directories and all.
fn discard(path: &Path) {
    fn writable(path: &Path) {
        if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
            for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                writable(&entry.path());
            }
        }
    }
    writable(path);
    let _ = remove_any(path);
}

fn partial(to: &Path) -> PathBuf {
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let n = SERIAL.fetch_add(1, Ordering::Relaxed);
    let name = OsString::from(format!(".desk-files-partial.{}.{n}", std::process::id()));
    to.with_file_name(name)
}

/// Copy `from` to the new path `to`.
pub fn copy(from: &Path, to: &Path, cancel: Cancel) -> io::Result<()> {
    check_destination(from, to)?;
    let temporary = partial(to);
    if exists(&temporary) {
        return Err(error(format!("{} is in the way", temporary.display())));
    }
    let done = copy_tree(from, &temporary, cancel).and_then(|()| rename_new(&temporary, to));
    if done.is_err() {
        discard(&temporary);
    }
    done
}

/// Move `from` to the new path `to`, copying if that is on another file system.
pub fn move_to(from: &Path, to: &Path, cancel: Cancel) -> io::Result<()> {
    check_destination(from, to)?;
    match rename_new(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_and_remove(from, to, cancel),
        done => done,
    }
}

fn copy_and_remove(from: &Path, to: &Path, cancel: Cancel) -> io::Result<()> {
    copy(from, to, cancel)?;
    remove_any(from).map_err(|e| error(format!("copied, but not all of the source could be removed: {e}")))
}

fn remove_any(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        // The standard library does not follow links, also ones swapped in while it works.
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Refuse the root, the home directory and what holds it.
fn spare(path: &Path, home: Option<&Path>) -> io::Result<()> {
    let is_link = fs::symlink_metadata(path)?.is_symlink();
    let real = if is_link { path.to_path_buf() } else { fs::canonicalize(path)? };
    let holds_home = home.and_then(|h| fs::canonicalize(h).ok()).is_some_and(|h| h.starts_with(&real));
    if real.parent().is_none() || (!is_link && holds_home) {
        return Err(error("refusing to delete the root or the home directory"));
    }
    Ok(())
}

/// Delete for good.
pub fn remove(path: &Path, home: Option<&Path>) -> io::Result<()> {
    spare(path, home)?;
    remove_any(path)
}

/// Move to the trash (the freedesktop one of the file's file system).
pub fn trash(path: &Path, home: Option<&Path>) -> io::Result<()> {
    spare(path, home)?;
    trash::delete(path).map_err(|e| error(e.to_string()))
}

/// Give `path` another name in the same directory.
pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    let mut parts = Path::new(name).components();
    if !matches!((parts.next(), parts.next()), (Some(Component::Normal(n)), None) if n == name) {
        return Err(error("a name, without `/` (`move` moves)"));
    }
    let to = path.with_file_name(name);
    check_destination(path, &to)?;
    rename_new(path, &to)?;
    Ok(to)
}

/// Make a new empty file, and the directories it needs.
pub fn create_file(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new().write(true).create_new(true).open(path).map(drop)
}

/// Make a new directory, and the ones it needs.
pub fn create_dir(path: &Path) -> io::Result<()> {
    if exists(path) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} exists already", path.display())));
    }
    fs::create_dir_all(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, os::unix::fs::MetadataExt, os::unix::fs::symlink};

    fn never() -> impl FnMut() -> bool {
        || false
    }

    fn tree(root: &Path) -> PathBuf {
        let top = root.join("top");
        fs::create_dir_all(top.join("sub")).unwrap();
        fs::write(top.join("sub/file"), "data").unwrap();
        fs::write(top.join(OsStr::from_bytes(b"\xff")), "x").unwrap();
        fs::write(root.join("outside"), "keep").unwrap();
        fs::create_dir(root.join("kept")).unwrap();
        fs::write(root.join("kept/inner"), "keep").unwrap();
        symlink("../outside", top.join("link")).unwrap();
        symlink("../kept", top.join("dirlink")).unwrap();
        fs::create_dir(top.join("locked")).unwrap();
        fs::write(top.join("locked/x"), "x").unwrap();
        fs::set_permissions(top.join("locked"), fs::Permissions::from_mode(0o500)).unwrap();
        top
    }

    fn unlock(path: &Path) {
        let _ = fs::set_permissions(path.join("locked"), fs::Permissions::from_mode(0o700));
    }

    fn check(copy: &Path) {
        assert_eq!(fs::read_to_string(copy.join("sub/file")).unwrap(), "data");
        assert_eq!(fs::read_to_string(copy.join(OsStr::from_bytes(b"\xff"))).unwrap(), "x");
        assert_eq!(fs::read_link(copy.join("link")).unwrap(), Path::new("../outside"));
        assert_eq!(fs::read_link(copy.join("dirlink")).unwrap(), Path::new("../kept"));
        assert_eq!(fs::metadata(copy.join("locked")).unwrap().mode() & 0o777, 0o500);
    }

    #[test]
    fn copies_keep_links_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let top = tree(dir.path());
        let to = dir.path().join("copy");
        copy(&top, &to, &mut never()).unwrap();
        check(&to);
        check(&top);
        assert!(copy(&top, &to, &mut never()).is_err());
        assert!(copy(&top.join("sub/file"), &dir.path().join("outside"), &mut never()).is_err());
        assert_eq!(fs::read_to_string(dir.path().join("outside")).unwrap(), "keep");
        // Onto a link, also a dangling one.
        symlink("nowhere", dir.path().join("dangling")).unwrap();
        assert!(copy(&top.join("sub/file"), &dir.path().join("dangling"), &mut never()).is_err());
        assert!(!dir.path().join("nowhere").exists());
        unlock(&top);
        unlock(&to);
    }

    #[test]
    fn a_copy_drops_set_uid() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("s");
        fs::write(&from, "x").unwrap();
        fs::set_permissions(&from, fs::Permissions::from_mode(0o4755)).unwrap();
        copy(&from, &dir.path().join("t"), &mut never()).unwrap();
        assert_eq!(fs::metadata(dir.path().join("t")).unwrap().mode() & 0o7777, 0o755);
    }

    #[test]
    fn nothing_goes_into_itself() {
        let dir = tempfile::tempdir().unwrap();
        let top = tree(dir.path());
        assert!(copy(&top, &top.join("sub/again"), &mut never()).is_err());
        assert!(move_to(&top, &top.join("again"), &mut never()).is_err());
        symlink(top.join("sub"), dir.path().join("way")).unwrap();
        assert!(copy(&top, &dir.path().join("way/again"), &mut never()).is_err());
        assert_eq!(fs::read_dir(top.join("sub")).unwrap().count(), 1);
        unlock(&top);
    }

    #[test]
    fn a_cancelled_or_failed_copy_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let top = tree(dir.path());
        let mut left = 4;
        let mut cancel = || {
            left -= 1;
            left == 0
        };
        assert!(copy(&top, &dir.path().join("copy"), &mut cancel).is_err());
        rustix::fs::mknodat(CWD, top.join("sub/pipe"), rustix::fs::FileType::Fifo, 0o600.into(), 0).unwrap();
        assert!(copy(&top, &dir.path().join("copy"), &mut never()).is_err());
        let mut names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["kept", "outside", "top"]);
        unlock(&top);
    }

    #[test]
    fn removing_follows_no_link() {
        let dir = tempfile::tempdir().unwrap();
        let top = tree(dir.path());
        unlock(&top);
        remove(&top.join("dirlink"), None).unwrap();
        assert!(dir.path().join("kept/inner").exists());
        symlink("../kept", top.join("dirlink")).unwrap();
        remove(&top, None).unwrap();
        assert!(dir.path().join("kept/inner").exists());
        assert!(dir.path().join("outside").exists());
        let home = dir.path().join("kept");
        assert!(remove(&home, Some(&home)).is_err());
        assert!(remove(dir.path(), Some(&home)).is_err());
        assert!(remove(Path::new("/"), None).is_err());
        symlink("kept", dir.path().join("to-home")).unwrap();
        remove(&dir.path().join("to-home"), Some(&home)).unwrap();
        assert!(home.join("inner").exists());
    }

    #[test]
    fn renaming_stays_in_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "a").unwrap();
        fs::write(dir.path().join("b"), "b").unwrap();
        for bad in ["b", "", ".", "..", "x/y", "x/", "/x", "a"] {
            assert!(rename(&file, bad).is_err(), "{bad:?}");
        }
        assert_eq!(rename(&file, "c").unwrap(), dir.path().join("c"));
        assert_eq!(fs::read_to_string(dir.path().join("b")).unwrap(), "b");
    }

    #[test]
    fn making_is_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        create_file(&dir.path().join("x/y/z")).unwrap();
        assert!(create_file(&dir.path().join("x/y/z")).is_err());
        assert!(create_dir(&dir.path().join("x/y")).is_err());
        create_dir(&dir.path().join("x/w/v")).unwrap();
    }

    #[test]
    fn a_move_to_another_file_system_copies_then_removes() {
        let dir = tempfile::tempdir().unwrap();
        // /dev/shm is its own tmpfs; where it is the same one as the temporary directory, only the fallback runs.
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else { return };
        let top = tree(dir.path());
        let to = other.path().join("moved");
        unlock(&top);
        fs::set_permissions(top.join("locked"), fs::Permissions::from_mode(0o700)).unwrap();
        if fs::metadata(dir.path()).unwrap().dev() == fs::metadata(other.path()).unwrap().dev() {
            copy_and_remove(&top, &to, &mut never()).unwrap();
        } else {
            move_to(&top, &to, &mut never()).unwrap();
        }
        assert!(!top.exists());
        assert_eq!(fs::read_to_string(to.join("sub/file")).unwrap(), "data");
        assert_eq!(fs::read_link(to.join("dirlink")).unwrap(), Path::new("../kept"));
        assert!(dir.path().join("kept/inner").exists());
    }
}
