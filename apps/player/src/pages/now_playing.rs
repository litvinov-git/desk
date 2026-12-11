//! Now playing: the album cover and the queue. Wide window: cover left, tracks right.
//! Tall window: cover on top, tracks below. Search, sort and the options of a song open in place.

use super::prompt::{INVERT, Out, Prompt};
use super::{Env, cover_page, heading, text_size};
use crate::{
    backend::Backend,
    config::Keys,
    covers::Covers,
    library,
    player::{Cmd, Track},
};
use deskkit::{
    items,
    widgets::{Entry, entry, numbered_row},
};
use deskkit_core::text::fmt_time;
use egui::{Event, Ui};
use mpdgrid_core::options::Target;

/// The queue page's state: the prompts and the highlight (in `prompt`), and the last sort used, which the sort guide
/// underlines. Nothing used yet counts as "number", the order an album is queued in.
#[derive(Default)]
pub struct State {
    pub prompt: Prompt,
    /// The last order picked was random, not by number.
    random: bool,
    /// The queue was inverted since that order was picked.
    inverted: bool,
}

impl State {
    /// The highlight starts on the song that is playing.
    pub fn focus_playing(&mut self, position: usize) {
        if !self.prompt.searching() {
            self.prompt.selected = position;
            self.prompt.reveal = true;
        }
    }

    /// The queue was replaced by an album, which is in number order again.
    pub fn reset_sort(&mut self) {
        (self.random, self.inverted) = (false, false);
    }

    /// Feeds one input event: the keys that open the prompts, and the letters of the sort list.
    pub fn handle(&mut self, event: &Event, keys: &Keys, queue: &[Track], playing: Option<usize>, backend: &Backend) {
        if let Out::Sort(c) = self.prompt.handle(event, keys) {
            self.sort(c, queue, playing, backend);
        }
    }

    /// Reorders the queue for a sort letter, remembers it and closes the sort list.
    fn sort(&mut self, letter: char, queue: &[Track], playing: Option<usize>, backend: &Backend) {
        if !reorder(letter, queue, playing, backend) {
            return;
        }
        match letter {
            INVERT => self.inverted = !self.inverted,
            _ => (self.random, self.inverted) = (letter == 'r', false),
        }
        self.prompt.done_sorting();
    }

    /// The sort guide's entries.
    fn sort_entries(&self) -> Vec<Entry> {
        let current = [!self.random, self.random, self.inverted];
        SORTS.iter().zip(current).map(|((key, name), current)| entry(key, name, current)).collect()
    }
}

/// The sort letters of the queue and what they are called: number (the right order), random and invert.
const SORTS: [(&str, &str); 3] = [("n", "number"), ("r", "random"), ("i", "invert")];

/// Puts the queue in the order a sort letter asks for. Returns false for a letter that is not a sort.
fn reorder(letter: char, queue: &[Track], playing: Option<usize>, backend: &Backend) -> bool {
    let Some(ids) = library::queue_order(letter, queue, playing) else { return false };
    backend.send(Cmd::Order(ids));
    true
}

/// `focused`: the queue has the keyboard, so the highlighted row is marked.
pub fn show(
    ui: &mut Ui,
    st: &mut State,
    focused: bool,
    env: &Env,
    current: &Track,
    covers: &mut Covers,
    backend: &Backend,
) {
    let cover = library::cover_of(env.albums, current);

    cover_page(ui, &cover, covers, |ui| tracks(ui, st, focused, env, current, backend));
}

/// The heading, the search field or sort list when open, and the songs, under the cover.
fn tracks(ui: &mut Ui, st: &mut State, focused: bool, env: &Env, current: &Track, backend: &Backend) {
    let queue = env.queue;
    let size = text_size(ui, env.np_scale);
    let album = current.tag("Album").unwrap_or("");
    heading(ui, env.np_scale, album, current.artist.as_deref().unwrap_or(""));
    ui.add_space(size * 1.15);

    let playing = env.playing;
    // The search field and the sort list are there only while open, above the songs.
    let entries = st.sort_entries();
    if let Some(letter) = st.prompt.controls(ui, "queue", &entries, focused) {
        st.sort(letter, queue, playing, backend);
    }
    // The rows shown: every song in the queue's order, or the matches of a search, best first.
    let visible =
        st.prompt.matches(queue.iter().map(Track::haystack)).unwrap_or_else(|| (0..queue.len()).collect::<Vec<_>>());

    // Enter or a click on a song plays it (and closes the search).
    let picked = items::list(ui, &mut st.prompt, focused, env.pointed, visible.len(), size, |ui, i, lit| {
        let song = visible[i];
        let s = &queue[song];
        let len = s.duration.map_or(String::new(), |d| fmt_time(d.as_secs_f64()));
        numbered_row(ui, size, song + 1, s.name(), &len, playing == Some(song), lit)
    });
    if let Some(&song) = picked.and_then(|i| visible.get(i)) {
        backend.send(Cmd::PlayPos(song as u32));
        st.prompt.close_after_play();
    }
    let selected = st.prompt.selected;
    st.prompt.answer_options(
        focused,
        || visible.get(selected).map(|&i| Target::Song(queue[i].file.clone())),
        || Some(Target::Song(current.file.clone())),
    );
}
