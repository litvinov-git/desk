//! Starting the desktop's own tools (the launcher, the lock client) with a
//! grant that comes from the configuration, so that they need no prompt.
//! Tools are started by absolute path only, never looked up in `PATH`, and only
//! if the file is one only root could have put there.

use std::{
    fs::File,
    io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            process::CommandExt,
        },
    },
    path::{Component, Path},
    process::Command,
};

use super::grants::{NewGrant, Pidfd};
use crate::{settings::Tool, state::State};

/// Opens a tool for running. The file, and every directory above it, must
/// belong to one of `owners`, and nobody else may be able to write to them;
/// symlinks are followed first, so the checks are of what is really run. The
/// returned file is what is to be run, not the path.
pub fn open_checked(path: &Path, owners: &[u32]) -> io::Result<File> {
    let refuse = |why: String| Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return refuse(format!("{} is not a plain absolute path", path.display()));
    }
    let real = path.canonicalize()?;
    for dir in real.ancestors().skip(1) {
        let meta = std::fs::metadata(dir)?;
        if !owners.contains(&meta.uid()) || meta.mode() & 0o022 != 0 {
            return refuse(format!("{} is not closed to other users", dir.display()));
        }
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&real)?;
    // Checked on the descriptor, so that it is the thing that will run.
    let meta = file.metadata()?;
    if !meta.is_file()
        || !owners.contains(&meta.uid())
        || meta.mode() & 0o022 != 0
        || meta.mode() & 0o111 == 0
    {
        return refuse(format!(
            "{} is not an executable file closed to other users",
            real.display()
        ));
    }
    Ok(file)
}

/// Whose files tools may be. In a debug build also the user's own, so that
/// `target/` works; release builds accept only root.
pub fn trusted_owners() -> Vec<u32> {
    let mut owners = vec![0];
    if cfg!(debug_assertions) {
        owners.push(super::socket::euid());
    }
    owners
}

impl State {
    /// Starts the tools of the configuration, each with its grant. A tool that
    /// cannot be started safely is skipped, with a warning.
    pub(super) fn start_tools(&mut self) {
        for tool in self.config.tools {
            match self.start_tool(tool) {
                Ok(()) => {}
                Err(err) => tracing::warn!(path = tool.path, %err, "a tool was not started"),
            }
        }
    }

    fn start_tool(&mut self, tool: &Tool) -> io::Result<()> {
        if !self.ipc.grants.enabled {
            return Err(io::Error::other("grants are off"));
        }
        let file = open_checked(Path::new(tool.path), &trusted_owners())?;
        // The kernel runs the open file, not whatever the path means by now.
        let mut command = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()));
        command.arg0(tool.path).args(tool.args);
        self.set_client_env(&mut command);
        let child = command.spawn()?;
        // The child is not waited for yet, so its number is still its own.
        let pidfd = Pidfd::open(child.id())?;
        self.ipc.tools.push(child);
        let id = self.ipc.grants.add(NewGrant {
            parent: None,
            pidfd,
            scopes: tool.ring.scopes().to_vec(),
            descendants: false,
            expires: None,
            startup: true,
        })?;
        tracing::info!(path = tool.path, grant = id, "started a tool");
        Ok(())
    }

    /// Collects tools that have exited, so none stays a zombie.
    pub(super) fn reap_tools(&mut self) {
        self.ipc
            .tools
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_that_others_cannot_change_are_run() {
        let root = [0];
        let me = [super::super::socket::euid()];
        // A root owned binary in root owned directories.
        if Path::new("/usr/bin/true").exists() {
            assert!(open_checked(Path::new("/usr/bin/true"), &root).is_ok());
            assert!(open_checked(Path::new("/usr/bin/true"), &me).is_err() || me == [0]);
        }
        assert!(open_checked(Path::new("usr/bin/true"), &root).is_err());
        assert!(open_checked(Path::new("/usr/../usr/bin/true"), &root).is_err());
        assert!(
            open_checked(Path::new("/usr/bin"), &root).is_err(),
            "a directory"
        );
        assert!(open_checked(Path::new("/nonexistent/tool"), &root).is_err());

        // Under /tmp, which anyone can write to.
        let dir = std::env::temp_dir().join(format!("tools-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tool");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        if me != [0] {
            assert!(
                open_checked(&file, &me).is_err(),
                "/tmp is writable by others"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
