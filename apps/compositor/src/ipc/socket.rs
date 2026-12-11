//! Creating the socket so that nobody else can use it or get in its way.

use std::{
    ffi::OsStr,
    io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
};

pub struct Bound {
    pub listener: UnixListener,
    pub path: PathBuf,
}

pub fn euid() -> u32 {
    // Safety: no arguments, cannot fail.
    unsafe { libc::geteuid() }
}

fn refuse(kind: io::ErrorKind, message: &str) -> io::Error {
    io::Error::new(kind, message)
}

/// Listens on `compositor-<wayland socket name>.sock` in `dir`, the user's
/// runtime directory. Named after the Wayland socket so that a nested instance
/// never replaces the socket of the session it runs in.
///
/// The directory must be a real directory of the user's, closed to everyone
/// else: that, not the socket's own mode, is what keeps others out. A socket
/// left by a crashed instance is replaced; one that answers is never touched,
/// and neither is anything that is not a socket of the user's.
pub fn bind(dir: &Path, wayland_name: &OsStr) -> io::Result<Bound> {
    let name = wayland_name
        .to_str()
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .ok_or_else(|| refuse(io::ErrorKind::InvalidInput, "unusable Wayland socket name"))?;

    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(refuse(
            io::ErrorKind::InvalidInput,
            "the runtime directory is not a directory (or is a symlink)",
        ));
    }
    if meta.uid() != euid() {
        return Err(refuse(
            io::ErrorKind::PermissionDenied,
            "the runtime directory belongs to someone else",
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(refuse(
            io::ErrorKind::PermissionDenied,
            "the runtime directory is open to others",
        ));
    }

    let path = dir.join(format!("compositor-{name}.sock"));
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_socket() || meta.uid() != euid() {
                return Err(refuse(
                    io::ErrorKind::AlreadyExists,
                    "something that is not our socket is in the way",
                ));
            }
            match UnixStream::connect(&path) {
                Ok(_) => {
                    return Err(refuse(
                        io::ErrorKind::AddrInUse,
                        "another instance is listening",
                    ));
                }
                Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => {
                    std::fs::remove_file(&path)?;
                }
                Err(err) => return Err(err),
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }

    let listener = UnixListener::bind(&path)?;
    let finished = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .and_then(|()| listener.set_nonblocking(true));
    if let Err(err) = finished {
        let _ = std::fs::remove_file(&path);
        return Err(err);
    }
    Ok(Bound { listener, path })
}

/// The user id of the process on the other end.
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = size_of::<libc::ucred>() as libc::socklen_t;
    // Safety: the pointer and length describe `credentials`.
    let status = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &mut length,
        )
    };
    if status == 0 {
        Ok(credentials.uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        os::unix::fs::{DirBuilderExt, symlink},
        sync::atomic::{AtomicU32, Ordering},
    };

    use super::*;

    /// A fresh directory closed to others, like the runtime directory. Removed
    /// with its contents when dropped.
    struct TempDir(PathBuf);

    impl std::ops::Deref for TempDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn private_dir() -> TempDir {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "compositor-ipc-test-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        TempDir(dir)
    }

    fn kind(result: io::Result<Bound>) -> io::ErrorKind {
        result.err().expect("should have been refused").kind()
    }

    #[test]
    fn the_socket_is_the_users_alone_and_named_after_the_display() {
        let dir = private_dir();
        let bound = bind(&dir, OsStr::new("wayland-7")).unwrap();
        assert_eq!(bound.path, dir.join("compositor-wayland-7.sock"));
        let meta = std::fs::symlink_metadata(&bound.path).unwrap();
        assert!(meta.file_type().is_socket());
        assert_eq!(meta.mode() & 0o777, 0o600);

        let client = UnixStream::connect(&bound.path).unwrap();
        assert_eq!(peer_uid(&client).unwrap(), euid());
    }

    #[test]
    fn a_second_instance_does_not_take_over_a_live_socket() {
        let dir = private_dir();
        let first = bind(&dir, OsStr::new("wayland-1")).unwrap();
        assert_eq!(
            kind(bind(&dir, OsStr::new("wayland-1"))),
            io::ErrorKind::AddrInUse
        );
        // It still answers.
        UnixStream::connect(&first.path).unwrap();
        // Another display name has its own socket.
        bind(&dir, OsStr::new("wayland-2")).unwrap();
    }

    #[test]
    fn a_socket_left_by_a_crash_is_replaced() {
        let dir = private_dir();
        let old = bind(&dir, OsStr::new("wayland-1")).unwrap();
        // Dropping a listener leaves its file behind, as a crash does.
        drop(old);
        let new = bind(&dir, OsStr::new("wayland-1")).unwrap();
        UnixStream::connect(&new.path).unwrap();
    }

    #[test]
    fn nothing_but_a_dead_socket_is_ever_removed() {
        let dir = private_dir();
        let path = dir.join("compositor-wayland-1.sock");

        std::fs::write(&path, "mine").unwrap();
        assert_eq!(
            kind(bind(&dir, OsStr::new("wayland-1"))),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        std::fs::remove_file(&path).unwrap();

        std::fs::write(dir.join("target"), "mine").unwrap();
        symlink(dir.join("target"), &path).unwrap();
        assert_eq!(
            kind(bind(&dir, OsStr::new("wayland-1"))),
            io::ErrorKind::AlreadyExists
        );
        assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(dir.join("target")).unwrap(), "mine");
    }

    #[test]
    fn a_directory_open_to_others_is_refused() {
        let dir = private_dir();
        std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            kind(bind(&dir, OsStr::new("wayland-1"))),
            io::ErrorKind::PermissionDenied
        );
        std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(0o770)).unwrap();
        assert_eq!(
            kind(bind(&dir, OsStr::new("wayland-1"))),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn a_symlinked_directory_is_refused() {
        let real = private_dir();
        let other = private_dir();
        let link = other.join("link");
        symlink(&*real, &link).unwrap();
        assert_eq!(
            kind(bind(&link, OsStr::new("wayland-1"))),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn names_that_could_escape_the_directory_are_refused() {
        let dir = private_dir();
        for name in ["", "../x", "a/b", "/etc"] {
            assert_eq!(
                kind(bind(&dir, OsStr::new(name))),
                io::ErrorKind::InvalidInput,
                "{name:?}"
            );
        }
    }
}
