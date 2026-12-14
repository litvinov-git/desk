//! Background cover loading: decode + downscale off the UI thread. The UI turns the pictures into textures.
//! Thumbnails are also cached on disk (`~/.cache/mpdgrid/covers`), keyed by track, its mtime and size.
//! Source order: image file in the album directory, then art embedded in the track (via MPD `readpicture`), then MPD `albumart`.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

/// What identifies a cover: its image file or, failing that, the track whose embedded art or MPD's `albumart` it is.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Cover {
    pub file: Option<PathBuf>,
    /// MPD-relative path of a track in the album.
    pub track: String,
    /// Last-modified time of that track; changes when the file (and its art) is replaced.
    pub stamp: String,
}

/// A cover at one thumbnail size.
type Key = (Cover, u32);
/// The jobs waiting for a worker (the most recent is taken first) and the signal that wakes the workers.
type Queue = Arc<(Mutex<Vec<Key>>, Condvar)>;

/// MPD allows 10 connections by default, so loading is capped well below that.
const WORKERS: usize = 4;

/// Gets the picture embedded in a track (by its file in the library) from the player.
pub type Art = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// A decoded cover thumbnail, ready for a toolkit to turn into a texture.
pub type Image = image::RgbaImage;

/// A finished job: the cover, its thumbnail size, and the picture (`None` = it failed to load).
pub type Loaded = (Cover, u32, Option<Image>);

/// Loads covers off the UI thread: thumbnails on disk, a pool of worker threads, the newest request first.
pub struct Loader {
    art: Art,
    disk: Option<PathBuf>,
    pending: HashSet<Key>,
    queue: Queue,
    started: bool,
    /// The loader is gone: the workers are to end.
    closed: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
    tx: Sender<(Key, Option<Image>)>,
    rx: Receiver<(Key, Option<Image>)>,
}

impl Loader {
    /// Makes an idle loader; `art` is for covers embedded in the music files, `wake` is called when a cover is ready.
    pub fn new(art: Art, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            art,
            disk: crate::config::dirs().map(|d| d.cache.join("covers")),
            pending: HashSet::new(),
            queue: Default::default(),
            started: false,
            closed: Default::default(),
            wake: Arc::new(wake),
            tx,
            rx,
        }
    }

    /// Asks for a cover at `size` (the max edge in pixels of the stored thumbnail), unless it is already on its way.
    pub fn request(&mut self, cover: &Cover, size: u32) {
        if !self.started {
            self.started = true;
            for _ in 0..WORKERS {
                let (q, tx, wake, art, disk) =
                    (self.queue.clone(), self.tx.clone(), self.wake.clone(), self.art.clone(), self.disk.clone());
                let closed = self.closed.clone();
                std::thread::spawn(move || worker(q, tx, wake, art, disk, closed));
            }
        }
        let key = (cover.clone(), size);
        if self.pending.insert(key.clone()) {
            self.queue.0.lock().unwrap().push(key);
            self.queue.1.notify_one();
        }
    }

    /// The covers that finished since the last call.
    pub fn finished(&mut self) -> Vec<Loaded> {
        let done: Vec<_> = self.rx.try_iter().collect();
        done.into_iter()
            .map(|(key, img)| {
                self.pending.remove(&key);
                (key.0, key.1, img)
            })
            .collect()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        let (jobs, signal) = &*self.queue;
        // Under the lock, so that no worker is between its check and its wait.
        let _jobs = jobs.lock();
        self.closed.store(true, Ordering::Relaxed);
        signal.notify_all();
    }
}

/// Takes the most recently requested cover first, so what scrolls into view loads first.
fn worker(
    queue: Queue,
    tx: Sender<(Key, Option<Image>)>,
    wake: Arc<dyn Fn() + Send + Sync>,
    art: Art,
    disk: Option<PathBuf>,
    closed: Arc<AtomicBool>,
) {
    let (jobs, signal) = &*queue;
    loop {
        let key = {
            let mut jobs = jobs.lock().unwrap();
            loop {
                if closed.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(k) = jobs.pop() {
                    break k;
                }
                jobs = signal.wait(jobs).unwrap();
            }
        };
        let img = load(&key.0, &art, key.1, disk.as_deref());
        if tx.send((key, img)).is_err() {
            return;
        }
        wake();
    }
}

/// Loads a thumbnail: from the disk cache, else decoded and downscaled from the source (and cached for next time).
fn load(cover: &Cover, art: &Art, size: u32, disk: Option<&Path>) -> Option<Image> {
    let cached = disk.map(|d| thumbnail(d, cover, size));
    if let Some(img) = cached.as_ref().and_then(|p| image::open(p).ok()) {
        return Some(img.to_rgba8());
    }
    let bytes = cover.file.as_ref().and_then(|p| std::fs::read(p).ok()).or_else(|| art(&cover.track))?;
    let thumb = image::load_from_memory(&bytes).ok()?.thumbnail(size, size);
    if let Some(p) = cached {
        // Write-then-rename so a crash never leaves a half-written file behind.
        let tmp = p.with_extension("tmp");
        let _ = std::fs::create_dir_all(p.parent()?);
        if thumb.to_rgb8().save_with_format(&tmp, image::ImageFormat::Jpeg).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
    Some(thumb.to_rgba8())
}

/// Where the thumbnail of a cover is kept.
fn thumbnail(disk: &Path, cover: &Cover, size: u32) -> PathBuf {
    disk.join(format!("{:016x}.jpg", cache_key(cover, size)))
}

/// The cover as an image file, for the desktop: the album folder's picture, else a thumbnail (made now if need be).
pub fn file(cover: &Cover, art: &Art) -> Option<PathBuf> {
    if let Some(file) = &cover.file {
        return Some(file.clone());
    }
    let disk = crate::config::dirs()?.cache.join("covers");
    let path = thumbnail(&disk, cover, 1024);
    if !path.exists() {
        load(cover, art, 1024, Some(&disk))?;
    }
    path.exists().then_some(path)
}

/// Not stable across Rust versions, which only costs a one-time cache miss.
fn cache_key(cover: &Cover, size: u32) -> u64 {
    let mut h = DefaultHasher::new();
    (&cover.track, &cover.stamp, size).hash(&mut h);
    if let Some(p) = &cover.file {
        (p, std::fs::metadata(p).and_then(|m| m.modified()).ok()).hash(&mut h);
    }
    h.finish()
}
