//! Starting the desktop's own tools (the hub) with a grant that comes from the
//! configuration, so that they need no prompt, and starting them again when
//! they die. Tools are started by absolute path only, never looked up in
//! `PATH`, and only if the file is one only root could have put there.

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
    path::{Component, Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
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

/// A run shorter than this counts against a tool; after `TRIES` of them in a
/// row it is left alone, rather than started over and over.
const SHORT: Duration = Duration::from_secs(10);
const TRIES: u32 = 5;

/// A tool that was started and is looked after.
pub struct Running {
    tool: &'static Tool,
    child: Child,
    since: Instant,
    /// Short runs in a row before this one.
    failures: u32,
}

/// Whether a tool that ended with `code` (`None`: by a signal) after `ran` is
/// started again, and then its count of short runs. It is not after 0: it
/// wanted to end (the hub does when another one runs). Its 3, "the compositor
/// is gone", means a lost connection here, which a new start mends.
fn again(code: Option<i32>, ran: Duration, failures: u32) -> Option<u32> {
    if code == Some(0) {
        return None;
    }
    let failures = if ran < SHORT { failures + 1 } else { 0 };
    (failures < TRIES).then_some(failures)
}

impl State {
    /// Starts the tools of the configuration, each with its grant.
    pub fn start_tools(&mut self) {
        for tool in self.config.tools {
            self.run_tool(tool, 0);
        }
    }

    fn run_tool(&mut self, tool: &'static Tool, failures: u32) {
        if let Err(err) = self.start_tool(tool, failures) {
            tracing::warn!(path = tool.path, %err, "a tool was not started with its grant");
            if let Some(command) = tool.fallback {
                self.spawn(command);
            }
        }
    }

    fn start_tool(&mut self, tool: &'static Tool, failures: u32) -> io::Result<()> {
        if !self.ipc.grants.enabled {
            return Err(io::Error::other("grants are off"));
        }
        // A test of a nested debug build may take the tools from `target/`.
        let path = match (
            self.dev_env("COMPOSITOR_DEV_TOOL_DIR"),
            Path::new(tool.path).file_name(),
        ) {
            (Some(directory), Some(name)) => PathBuf::from(directory).join(name),
            _ => PathBuf::from(tool.path),
        };
        let file = open_checked(&path, &trusted_owners())?;
        // The kernel runs the open file, not whatever the path means by now.
        let mut command = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()));
        command.arg0(&path).args(tool.args);
        self.set_client_env(&mut command);
        let mut child = command.spawn()?;
        // The child is not waited for yet, so its number is still its own.
        let granted = Pidfd::open(child.id()).and_then(|pidfd| {
            self.ipc.grants.add(NewGrant {
                parent: None,
                pidfd,
                scopes: tool.scopes.to_vec(),
                descendants: false,
                expires: None,
                startup: true,
            })
        });
        match &granted {
            Ok(id) => tracing::info!(path = tool.path, grant = id, "started a tool"),
            // It runs without: the fallback would only start a second one.
            Err(err) => {
                tracing::warn!(path = tool.path, %err, "a tool got no grant");
                if !matches!(child.try_wait(), Ok(None)) {
                    return granted.map(drop);
                }
            }
        }
        self.ipc.tools.push(Running {
            tool,
            child,
            since: Instant::now(),
            failures,
        });
        Ok(())
    }

    /// Collects tools that have exited, so none stays a zombie, and starts
    /// again those that died. Called every second.
    pub(super) fn reap_tools(&mut self) {
        let mut ended = Vec::new();
        self.ipc.tools.retain_mut(|running| {
            let status = match running.child.try_wait() {
                Ok(None) => return true,
                Ok(Some(status)) => status,
                Err(err) => {
                    tracing::warn!(path = running.tool.path, %err, "lost a tool");
                    return false;
                }
            };
            ended.push((
                running.tool,
                status,
                running.since.elapsed(),
                running.failures,
            ));
            false
        });
        for (tool, status, ran, failures) in ended {
            match again(status.code(), ran, failures) {
                Some(failures) => {
                    tracing::warn!(path = tool.path, %status, "a tool ended; starting it again");
                    self.run_tool(tool, failures);
                }
                None => tracing::info!(path = tool.path, %status, "a tool ended"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_that_dies_is_started_again_but_not_over_and_over() {
        let (short, long) = (Duration::from_secs(1), Duration::from_secs(60));
        assert_eq!(again(Some(0), long, 0), None);
        assert_eq!(again(Some(3), short, 0), Some(1));
        assert_eq!(again(Some(1), long, 4), Some(0));
        assert_eq!(again(None, short, 0), Some(1));
        assert_eq!(again(Some(101), short, TRIES - 2), Some(TRIES - 1));
        assert_eq!(again(Some(101), short, TRIES - 1), None);
    }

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
