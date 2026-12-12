//! The grant table: which processes may use which scopes, keyed by the process
//! itself (a pidfd) and never by a pid number. `docs/control.md` has the design
//! and what was verified about identity.

use std::{
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    time::{Duration, Instant},
};

use protocol::{GrantInfo, Scope};

/// `SO_PEERPIDFD`, which `libc` may not have yet.
const SO_PEERPIDFD: libc::c_int = 77;
/// `_IOWR(0xFF, 11, struct pidfd_info)` with the first 64 bytes of the struct,
/// which is all this reads.
const PIDFD_GET_INFO: libc::c_ulong = 0xC040_FF0B;
const PIDFD_INFO_PID: u64 = 1;
/// Generations of parents to look through before giving up.
const MAX_DEPTH: usize = 64;

#[repr(C)]
#[derive(Default)]
struct PidfdInfo {
    mask: u64,
    cgroupid: u64,
    pid: u32,
    tgid: u32,
    ppid: u32,
    ids: [u32; 8],
    exit_code: i32,
}

/// A process. Holding the descriptor keeps its identity valid: the number in
/// `key` is never given to another process while the machine is up.
pub struct Pidfd(OwnedFd);

impl Pidfd {
    pub fn open(pid: u32) -> io::Result<Pidfd> {
        // Safety: plain system call; the result is checked.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // Safety: a new descriptor that nothing else owns.
        Ok(Pidfd(unsafe { OwnedFd::from_raw_fd(fd as i32) }))
    }

    /// The process on the other end of a connection, as it was when it connected.
    pub fn peer(stream: &UnixStream) -> io::Result<Pidfd> {
        let mut fd: libc::c_int = -1;
        let mut len = size_of::<libc::c_int>() as libc::socklen_t;
        // Safety: `fd` and `len` are valid for the size given.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                SO_PEERPIDFD,
                (&raw mut fd).cast(),
                &mut len,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        // Safety: the kernel gave us a new descriptor.
        Ok(Pidfd(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    /// The identity: the inode number of the pidfd.
    pub fn key(&self) -> io::Result<u64> {
        // Safety: `stat` is written by the call.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(self.0.as_raw_fd(), &mut stat) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(stat.st_ino)
    }

    fn info(&self) -> io::Result<(u32, u32)> {
        let mut info = PidfdInfo {
            mask: PIDFD_INFO_PID,
            ..Default::default()
        };
        // Safety: `info` is as large as the request says.
        if unsafe { libc::ioctl(self.0.as_raw_fd(), PIDFD_GET_INFO, &mut info) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if info.mask & PIDFD_INFO_PID == 0 {
            return Err(io::Error::other("the kernel does not report parents"));
        }
        Ok((info.pid, info.ppid))
    }

    pub fn pid(&self) -> io::Result<u32> {
        self.info().map(|(pid, _)| pid)
    }

    pub fn alive(&self) -> bool {
        let mut poll = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Safety: one valid `pollfd`; a pidfd is readable once the process is dead.
        unsafe { libc::poll(&mut poll, 1, 0) == 0 }
    }

    /// The parent, or `None` at the top. The parent's number is read twice
    /// with the parent's pidfd opened in between: if the parent had died and
    /// its number been reused, this process would have been reparented already.
    fn parent(&self) -> io::Result<Option<Pidfd>> {
        let (_, ppid) = self.info()?;
        if ppid == 0 {
            return Ok(None);
        }
        let parent = Pidfd::open(ppid)?;
        let (_, again) = self.info()?;
        if again != ppid {
            return Err(io::Error::other("the parent changed while being looked up"));
        }
        Ok(Some(parent))
    }

    /// The keys of this process and of each parent above it, nearest first. An
    /// error anywhere gives an error: callers treat that as no match.
    pub fn lineage(&self) -> io::Result<Vec<u64>> {
        let mut keys = vec![self.key()?];
        let mut current = self.parent()?;
        while let Some(process) = current {
            if keys.len() >= MAX_DEPTH {
                return Err(io::Error::other("too many generations"));
            }
            keys.push(process.key()?);
            current = process.parent()?;
        }
        Ok(keys)
    }
}

/// Whether this machine can tell processes apart as the grants need.
pub fn kernel_floor() -> Result<(), String> {
    let me = Pidfd::open(std::process::id()).map_err(|e| format!("pidfd_open: {e}"))?;
    let (pid, ppid) = me.info().map_err(|e| format!("PIDFD_GET_INFO: {e}"))?;
    // Safety: no arguments, cannot fail.
    if pid != std::process::id() || ppid != unsafe { libc::getppid() } as u32 {
        return Err("PIDFD_GET_INFO answered nonsense".into());
    }
    // A socket pair's peer is this very process.
    let (a, _b) = UnixStream::pair().map_err(|e| e.to_string())?;
    Pidfd::peer(&a).map_err(|e| format!("SO_PEERPIDFD: {e}"))?;
    Ok(())
}

pub struct Grant {
    pub id: u64,
    pub parent: Option<u64>,
    pub pidfd: Pidfd,
    pub key: u64,
    pub pid: u32,
    /// Sorted, without repeats.
    pub scopes: Vec<Scope>,
    pub descendants: bool,
    pub expires: Option<Instant>,
    pub startup: bool,
}

/// The new grant's terms.
pub struct NewGrant {
    pub parent: Option<u64>,
    pub pidfd: Pidfd,
    pub scopes: Vec<Scope>,
    pub descendants: bool,
    pub expires: Option<Instant>,
    pub startup: bool,
}

#[derive(Default)]
pub struct Grants {
    list: Vec<Grant>,
    next: u64,
    /// Off if the kernel cannot tell processes apart; then nothing is granted.
    pub enabled: bool,
}

/// What `exe` shows for a process, for people to read: its executable.
fn exe_of(pid: u32) -> String {
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "?".into())
}

pub fn expiry(ttl: Option<u64>) -> Option<Instant> {
    ttl.map(|secs| Instant::now() + Duration::from_secs(secs.min(10 * 365 * 24 * 3600)))
}

impl Grants {
    pub fn new() -> Grants {
        let enabled = match kernel_floor() {
            Ok(()) => true,
            Err(why) => {
                tracing::warn!(
                    why,
                    "grants are off: this kernel cannot tell processes apart"
                );
                false
            }
        };
        Grants {
            enabled,
            ..Default::default()
        }
    }

    pub fn get(&self, id: u64) -> Option<&Grant> {
        self.list.iter().find(|g| g.id == id)
    }

    /// Adds a grant. One that already exists for the process is replaced, with
    /// what was made from it.
    pub fn add(&mut self, new: NewGrant) -> io::Result<u64> {
        let key = new.pidfd.key()?;
        let pid = new.pidfd.pid()?;
        if let Some(old) = self.list.iter().find(|g| g.key == key).map(|g| g.id) {
            self.revoke(old);
        }
        self.next += 1;
        let id = self.next;
        let mut scopes = new.scopes;
        scopes.sort();
        scopes.dedup();
        tracing::info!(id, pid, scopes = ?scopes, parent = ?new.parent, startup = new.startup, "grant made");
        self.list.push(Grant {
            id,
            parent: new.parent,
            pidfd: new.pidfd,
            key,
            pid,
            scopes,
            descendants: new.descendants,
            expires: new.expires,
            startup: new.startup,
        });
        Ok(id)
    }

    /// Ends a grant and every grant made from it. Returns how many went.
    pub fn revoke(&mut self, id: u64) -> usize {
        let mut doomed = vec![id];
        let mut i = 0;
        while i < doomed.len() {
            let parent = doomed[i];
            doomed.extend(
                self.list
                    .iter()
                    .filter(|g| g.parent == Some(parent))
                    .map(|g| g.id),
            );
            i += 1;
        }
        let before = self.list.len();
        self.list.retain(|g| !doomed.contains(&g.id));
        let gone = before - self.list.len();
        if gone > 0 {
            tracing::info!(id, gone, "grants revoked");
        }
        gone
    }

    /// Ends grants whose time is up or whose process has exited.
    pub fn prune(&mut self) {
        let now = Instant::now();
        let ended: Vec<u64> = self
            .list
            .iter()
            .filter(|g| g.expires.is_some_and(|t| t <= now) || !g.pidfd.alive())
            .map(|g| g.id)
            .collect();
        for id in ended {
            self.revoke(id);
        }
    }

    /// The grant that applies to a process: its own, or the nearest one of a
    /// parent that covers descendants. Looked up afresh every time.
    pub fn effective(&self, process: &Pidfd) -> Option<&Grant> {
        if self.list.is_empty() {
            return None;
        }
        let lineage = process.lineage().ok()?;
        lineage.iter().enumerate().find_map(|(depth, key)| {
            self.list
                .iter()
                .find(|g| g.key == *key && (depth == 0 || g.descendants))
        })
    }

    pub fn infos(&self) -> Vec<GrantInfo> {
        let now = Instant::now();
        self.list
            .iter()
            .map(|g| GrantInfo {
                id: g.id,
                parent: g.parent,
                pid: g.pid,
                // Read now: a process that was granted before its exec has changed.
                exe: exe_of(g.pid),
                scopes: g.scopes.clone(),
                descendants: g.descendants,
                expires_in: g
                    .expires
                    .map(|t| t.saturating_duration_since(now).as_secs()),
                startup: g.startup,
            })
            .collect()
    }

    #[cfg(test)]
    /// Whether `id` is `of` or was made from it, directly or not.
    pub fn is_within(&self, id: u64, of: u64) -> bool {
        let mut at = Some(id);
        while let Some(current) = at {
            if current == of {
                return true;
            }
            at = self.get(current).and_then(|g| g.parent);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn the_kernel_can_tell_processes_apart() {
        kernel_floor().unwrap();
    }

    #[test]
    fn a_process_is_found_among_its_parents_and_not_the_other_way() {
        let me = Pidfd::open(std::process::id()).unwrap();
        let mut child = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let kid = Pidfd::open(child.id()).unwrap();
        let mine = me.key().unwrap();
        assert!(kid.lineage().unwrap().contains(&mine));
        assert!(!me.lineage().unwrap().contains(&kid.key().unwrap()));
        assert_ne!(mine, kid.key().unwrap());
        assert!(kid.alive());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!kid.alive());
        // Its identity outlives it.
        assert!(kid.key().is_ok());
    }

    fn new(pidfd: Pidfd, parent: Option<u64>, scopes: &[Scope], descendants: bool) -> NewGrant {
        NewGrant {
            parent,
            pidfd,
            scopes: scopes.to_vec(),
            descendants,
            expires: None,
            startup: false,
        }
    }

    #[test]
    fn grants_apply_to_the_process_and_only_to_children_when_asked() {
        let mut grants = Grants::new();
        let me = Pidfd::open(std::process::id()).unwrap();
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        let kid = Pidfd::open(child.id()).unwrap();
        assert!(grants.effective(&kid).is_none());

        let id = grants
            .add(new(
                Pidfd::open(std::process::id()).unwrap(),
                None,
                &[Scope::Inspect],
                false,
            ))
            .unwrap();
        assert_eq!(grants.effective(&me).unwrap().id, id);
        assert!(
            grants.effective(&kid).is_none(),
            "not inherited unless asked"
        );

        let wide = grants
            .add(new(
                Pidfd::open(std::process::id()).unwrap(),
                None,
                &[Scope::Inspect],
                true,
            ))
            .unwrap();
        assert!(grants.get(id).is_none(), "one grant per process");
        assert_eq!(grants.effective(&kid).unwrap().id, wide);

        // A closer grant wins, and revoking the outer one takes it with it.
        let inner = grants
            .add(new(
                Pidfd::open(child.id()).unwrap(),
                Some(wide),
                &[Scope::Inspect],
                false,
            ))
            .unwrap();
        assert_eq!(grants.effective(&kid).unwrap().id, inner);
        assert!(grants.is_within(inner, wide));
        assert_eq!(grants.revoke(wide), 2);
        assert!(grants.effective(&kid).is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn grants_end_with_their_process_and_their_time() {
        let mut grants = Grants::new();
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        grants
            .add(new(
                Pidfd::open(child.id()).unwrap(),
                None,
                &[Scope::Inspect],
                false,
            ))
            .unwrap();
        let mut timed = new(
            Pidfd::open(std::process::id()).unwrap(),
            None,
            &[Scope::Inspect],
            false,
        );
        timed.expires = Some(Instant::now());
        grants.add(timed).unwrap();
        grants.prune();
        assert_eq!(grants.infos().len(), 1, "the one past its time is gone");
        child.kill().unwrap();
        child.wait().unwrap();
        grants.prune();
        assert!(
            grants.infos().is_empty(),
            "the one whose process exited is gone"
        );
    }

    #[test]
    fn the_peer_of_a_socket_is_its_process() {
        let (a, _b) = UnixStream::pair().unwrap();
        let peer = Pidfd::peer(&a).unwrap();
        let me = Pidfd::open(std::process::id()).unwrap();
        assert_eq!(peer.key().unwrap(), me.key().unwrap());
    }
}
