//! The player behind the UI, on a worker thread. The UI reads `Shared` and sends `Cmd`s; which player that is, only
//! this module knows. To add another one, implement `Source` and pick it in `connect` and `art`.

mod mpd;

pub mod fake;

use crate::{
    config::Config,
    covers::Art,
    library::Album,
    mpris::Media,
    player::{Cmd, Status, Track},
};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
};
use std::{thread, time::Duration};

/// What a `Source` returns: any of its errors means the connection is to be made again.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A connection to a player.
pub trait Source {
    /// Every album of the library.
    fn library(&mut self) -> Result<Vec<Album>>;
    /// The names of the stored playlists.
    fn playlists(&mut self) -> Result<Vec<String>>;
    /// What is playing, and how far along it is.
    fn status(&mut self) -> Result<Status>;
    /// The songs queued up, in play order.
    fn queue(&mut self) -> Result<Vec<Track>>;
    /// Carries out one command.
    fn run(&mut self, cmd: Cmd) -> Result<()>;
}

/// Connects to the configured player.
fn connect(cfg: &Config) -> Result<Box<dyn Source>> {
    Ok(Box::new(mpd::Mpd::connect(cfg)?))
}

/// What a UI gives the backend to call when the state changed and a frame is due.
pub type Wake = Box<dyn Fn() + Send>;

/// How to get the picture embedded in a track of the configured player.
pub fn art(cfg: &Config) -> Art {
    mpd::art(cfg.mpd_addr.clone())
}

/// What the worker thread publishes for the UI to read every frame.
#[derive(Default)]
pub struct Shared {
    /// The library, shared so that a frame does not copy it.
    pub albums: Arc<Vec<Album>>,
    pub queue: Vec<Track>,
    /// The names of the stored playlists.
    pub playlists: Vec<String>,
    pub status: Option<Status>,
    /// Why there is no connection, while there is none.
    pub error: Option<String>,
}

/// The worker thread as the UI sees it: the state it publishes, and the channel commands go through.
pub struct Backend {
    pub shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
}

impl Backend {
    /// Starts the worker thread on the configured player. It connects, reconnects after an error, serves the desktop's
    /// media controls, and calls `wake` whenever the state changes (so an idle player costs no frames).
    pub fn spawn(cfg: Config, wake: impl Fn() + Send + 'static) -> Self {
        let label = cfg.mpd_addr.clone();
        let art = art(&cfg);
        // The media keys are served on the worker and not by the UI, which gets no frames while its window is hidden.
        let media = move |tx| Some(Media::start(tx, art));
        Self::with_source(label, move || connect(&cfg), media, Box::new(wake))
    }

    /// Like `spawn`, but with no desktop media controls: for a view of the player that comes and goes inside another
    /// program. The thread ends soon after the `Backend` is dropped.
    pub fn quiet(cfg: Config, wake: impl Fn() + Send + 'static) -> Self {
        let label = cfg.mpd_addr.clone();
        Self::with_source(label, move || connect(&cfg), |_| None, Box::new(wake))
    }

    /// Starts the worker thread on any `Source`; `media` makes the desktop controls, if there are any.
    pub fn with_source(
        label: String,
        connect: impl Fn() -> Result<Box<dyn Source>> + Send + 'static,
        media: impl FnOnce(Sender<Cmd>) -> Option<Media> + Send + 'static,
        wake: Wake,
    ) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = mpsc::channel();
        let (s, to_worker) = (shared.clone(), tx.clone());
        thread::spawn(move || {
            let mut media = media(to_worker);
            loop {
                let Err(e) = session(&connect, &s, &rx, &*wake, &mut media) else { break };
                let message = Some(format!("{label}: {e}"));
                let changed = {
                    let mut s = s.lock().unwrap();
                    let changed = s.error != message;
                    s.error = message;
                    changed
                };
                if changed {
                    wake();
                }
                if let Some(media) = &mut media {
                    media.gone();
                }
                thread::sleep(Duration::from_secs(2));
                // Nothing reads the state any more: there is no one to connect again for.
                if Arc::strong_count(&s) == 1 {
                    break;
                }
            }
        });
        Self { shared, tx }
    }

    /// Queues a command for the worker (ignored if the worker is gone).
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

/// One connection's life: load the library, then poll the status and the queue and run commands until an error.
/// The UI is only woken when something changed, so a paused player costs no redraws.
fn session(
    connect: &dyn Fn() -> Result<Box<dyn Source>>,
    shared: &Mutex<Shared>,
    rx: &Receiver<Cmd>,
    wake: &dyn Fn(),
    media: &mut Option<Media>,
) -> Result<()> {
    let mut source = connect()?;
    let albums = Arc::new(source.library()?);
    {
        let mut s = shared.lock().unwrap();
        s.albums = albums.clone();
        s.error = None;
    }
    refresh_playlists(source.as_mut(), shared);
    wake();
    let mut queue = Vec::new();
    let mut seen: Option<Status> = None;
    loop {
        // Poll first so the first status is there right after connecting, not 300 ms later.
        let status = source.status()?;
        if seen.as_ref() != Some(&status) {
            let fresh = seen.as_ref().is_none_or(|s| s.queue_version != status.queue_version);
            if fresh {
                queue = source.queue()?;
            }
            {
                let mut s = shared.lock().unwrap();
                if fresh {
                    s.queue = queue.clone();
                }
                s.status = Some(status.clone());
            }
            wake();
            seen = Some(status.clone());
        }
        if let Some(media) = media {
            media.update(&status, &queue, &albums);
        }

        let cmd = match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(cmd) => Some(cmd),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // What the UI asked for, and what the media keys did.
        let from_media = media.as_ref().map(|m| m.commands(&status, &queue)).unwrap_or_default();
        for cmd in cmd.into_iter().chain(from_media) {
            if let (Cmd::Seek(secs), Some(media)) = (&cmd, &*media) {
                media.seeked(*secs);
            }
            let playlist = matches!(cmd, Cmd::Playlist(..));
            source.run(cmd)?;
            if playlist {
                refresh_playlists(source.as_mut(), shared);
                wake();
            }
        }
    }
}

/// Reads the names of the stored playlists into the shared state (kept as they are if the player does not answer).
fn refresh_playlists(source: &mut dyn Source, shared: &Mutex<Shared>) {
    if let Ok(names) = source.playlists() {
        shared.lock().unwrap().playlists = names;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fake::Fake;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    /// Starts a backend on a fake player with no desktop controls; the count is how often it asked for a frame.
    fn start(ran: &Arc<Mutex<Vec<String>>>) -> (Backend, Arc<AtomicUsize>) {
        let (ran, frames) = (ran.clone(), Arc::new(AtomicUsize::new(0)));
        let wake = frames.clone();
        let connect = move || {
            let mut fake = Fake::new(3);
            fake.ran = ran.clone();
            Ok(Box::new(fake) as Box<dyn Source>)
        };
        let backend = Backend::with_source(
            "fake".into(),
            connect,
            |_| None,
            Box::new(move || {
                wake.fetch_add(1, Ordering::SeqCst);
            }),
        );
        (backend, frames)
    }

    /// Waits until `done` holds (the worker is on another thread).
    fn until(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn publishes_what_the_player_has_and_asks_for_a_frame() {
        let (backend, frames) = start(&Default::default());
        until(|| backend.shared.lock().unwrap().status.is_some());
        let shared = backend.shared.lock().unwrap();
        assert_eq!(
            (shared.albums.len(), shared.queue.len(), shared.playlists.clone()),
            (3, 10, vec!["mix".to_string()])
        );
        assert!(shared.error.is_none());
        assert!(frames.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn runs_commands_in_the_order_they_were_sent() {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let (backend, _) = start(&ran);
        backend.send(Cmd::Toggle);
        backend.send(Cmd::Seek(12.0));
        backend.send(Cmd::Playlist("mix".into(), vec!["a/one.flac".into()]));
        until(|| ran.lock().unwrap().len() == 3);
        assert_eq!(*ran.lock().unwrap(), ["Toggle", "Seek(12.0)", "Playlist(\"mix\", [\"a/one.flac\"])"]);
    }

    #[test]
    fn an_idle_player_asks_for_no_more_frames() {
        let (backend, frames) = start(&Default::default());
        until(|| backend.shared.lock().unwrap().status.is_some());
        thread::sleep(Duration::from_millis(100));
        let settled = frames.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(700));
        assert_eq!(frames.load(Ordering::SeqCst), settled);
    }

    #[test]
    fn a_failed_connection_is_published_with_the_reason() {
        let backend = Backend::with_source("here:1".into(), || Err("refused".into()), |_| None, Box::new(|| {}));
        until(|| backend.shared.lock().unwrap().error.is_some());
        assert_eq!(backend.shared.lock().unwrap().error.as_deref(), Some("here:1: refused"));
    }
}
