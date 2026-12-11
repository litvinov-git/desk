//! Albums: one per directory in the MPD database, with their sort orders and fuzzy search.

use crate::{covers::Cover, player::Track};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// An album: one folder of the MPD library, with what the grid shows about it.
pub struct Album {
    pub dir: String,
    pub name: String,
    pub artist: String,
    pub year: String,
    /// Last-modified timestamp of the first track (ISO 8601, sorts lexically).
    pub added: String,
    pub files: Vec<String>,
    /// The tags of the first song that describe the album (not one track): genre, label, composer and so on.
    pub tags: Vec<(String, String)>,
    /// The length of all the songs together, in seconds.
    pub length: f64,
    pub cover: Cover,
    /// "artist album year", lowercase: what a search matches against.
    pub search: String,
}

/// A new seed for a random order: the time.
pub fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

/// Where `item` falls in the random order that `seed` picks.
pub fn shuffled(seed: u64, item: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    (seed, item).hash(&mut h);
    h.finish()
}

/// The orders the album grid can be sorted in.
#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Artist,
    Title,
    Year,
    Added,
    Random,
}

impl Sort {
    /// Every order, in the order the sort list shows them.
    pub const ALL: [Sort; 5] = [Sort::Artist, Sort::Title, Sort::Year, Sort::Added, Sort::Random];

    /// The name shown in the sort list.
    pub fn label(self) -> &'static str {
        match self {
            Sort::Artist => "artist",
            Sort::Title => "title",
            Sort::Year => "year",
            Sort::Added => "new",
            Sort::Random => "random",
        }
    }

    /// The letter that picks this order in the sort list.
    pub fn key(self) -> char {
        match self {
            Sort::Artist => 'a',
            Sort::Title => 't',
            Sort::Year => 'y',
            Sort::Added => 'n',
            Sort::Random => 'r',
        }
    }

    /// The order a sort letter picks.
    pub fn from_key(c: char) -> Option<Sort> {
        Sort::ALL.into_iter().find(|s| s.key() == c)
    }

    /// The indices of `albums` in this order, reversed if asked. `seed` picks the shuffle for `Random`.
    pub fn order(self, albums: &[Album], reverse: bool, seed: u64) -> Vec<usize> {
        let mut v: Vec<&Album> = albums.iter().collect();
        self.apply(&mut v, reverse, seed);
        let base = albums.as_ptr() as usize;
        v.into_iter().map(|a| (std::ptr::from_ref(a) as usize - base) / size_of::<Album>()).collect()
    }

    /// Sorts `v`, then reverses it if asked. `seed` picks the shuffle for `Random`.
    pub fn apply(self, v: &mut [&Album], reverse: bool, seed: u64) {
        match self {
            Sort::Artist => v.sort_by_cached_key(|a| (a.artist.to_lowercase(), a.year.clone(), a.name.to_lowercase())),
            Sort::Title => v.sort_by_cached_key(|a| a.name.to_lowercase()),
            Sort::Year => v.sort_by_cached_key(|a| (a.year.clone(), a.artist.to_lowercase(), a.name.to_lowercase())),
            Sort::Added => v.sort_by(|a, b| b.added.cmp(&a.added)),
            Sort::Random => v.sort_by_cached_key(|a| shuffled(seed, &a.dir)),
        }
        if reverse {
            v.reverse();
        }
    }
}

/// The queue as a sort letter (`n` number, `r` random, `i` invert) puts it, as song ids for `Cmd::Order`, or `None` for
/// another letter. The song that is playing keeps playing: a random order puts it first.
pub fn queue_order(letter: char, queue: &[Track], playing: Option<usize>) -> Option<Vec<u32>> {
    let number =
        |s: &Track, tag: &str| s.tag(tag).and_then(|v| v.split('/').next()?.trim().parse::<u32>().ok()).unwrap_or(0);
    let mut songs: Vec<&Track> = queue.iter().collect();
    match letter {
        'n' => songs.sort_by_key(|s| (number(s, "Disc"), number(s, "Track"), s.file.clone())),
        'r' => {
            let seed = seed();
            songs.sort_by_cached_key(|s| shuffled(seed, s.id));
            if let Some(i) =
                playing.and_then(|p| queue.get(p)).and_then(|now| songs.iter().position(|s| s.id == now.id))
            {
                let now = songs.remove(i);
                songs.insert(0, now);
            }
        }
        'i' => songs.reverse(),
        _ => return None,
    }
    Some(songs.iter().map(|s| s.id).collect())
}

/// The cover of a song's album, or the song's own embedded art when its folder is not an album of the library.
pub fn cover_of(albums: &[Album], track: &Track) -> Cover {
    albums.iter().find(|a| a.dir == track.dir()).map_or_else(
        || Cover { file: None, track: track.file.clone(), stamp: track.modified.clone() },
        |a| a.cover.clone(),
    )
}

/// Builds an album from its folder, its files, their total length and the tags of its first file.
pub fn album(dir: String, files: Vec<String>, first: &Track, length: f64, music_dir: &Path) -> Album {
    let fallback = dir.rsplit('/').next().unwrap_or("").to_string();
    let name = first.tag("Album").map(str::to_string).unwrap_or(fallback);
    let artist = first.tag("AlbumArtist").or(first.artist.as_deref()).unwrap_or("").to_string();
    let year: String = first.tag("Date").unwrap_or("").chars().take(4).collect();
    let search = format!("{artist} {name} {year}").to_lowercase();
    // What is about the album, not about one track (those are shown for songs).
    let per_track = ["Title", "Track", "Disc", "Time", "Name", "Album", "Artist", "AlbumArtist"];
    let tags = first
        .tags
        .iter()
        .filter(|(k, _)| !per_track.iter().any(|t| t.eq_ignore_ascii_case(k)) && !k.to_lowercase().contains("trackid"))
        .cloned()
        .collect();
    Album {
        cover: Cover {
            file: find_cover(&music_dir.join(&dir)),
            track: files[0].clone(),
            stamp: first.modified.clone(),
        },
        added: first.modified.clone(),
        dir,
        name,
        artist,
        year,
        files,
        tags,
        length,
        search,
    }
}

/// Prefers cover/folder/front/album.{jpg,png}, otherwise any image in the directory.
fn find_cover(dir: &Path) -> Option<PathBuf> {
    let is_image = |p: &PathBuf| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        matches!(ext.as_str(), "jpg" | "jpeg" | "png")
    };
    let preferred = |p: &PathBuf| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        !matches!(stem.as_str(), "cover" | "folder" | "front" | "album")
    };
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(is_image).min_by_key(|p| (preferred(p), p.clone()))
}
