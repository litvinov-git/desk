# `player/egui/src/pages/options.rs`

The options of an item (add to a stored playlist, queue it, start a new playlist) and the pane that shows them.

## The options
- `Target`: `Album(folder)` or `Song(file)`; `files(albums)` gives the files it stands for.
- `Action`: `Queue`, `AddTo(name)`, `New(name)`; `run(target, albums, backend)` sends the matching `Cmd`.
- `Options { target, stage, name, focus }`: a small state machine. Stages: `Menu` (A add to, Q queue, N new), `Playlists`
  (1 to 9 pick a stored playlist), `Name` (a text field; Enter creates). `handle(event, close_key, playlists)` returns a
  `Step` (`Stay`, `Close` or `Do(action)`); Esc and the options key step back or close. `pick(key, playlists)` chooses an
  entry, for a typed key and a clicked one alike. `swallows_keys()` is true while no
  text field is open (the app then hides the typed keys from other widgets). `takes(event)` says whether the step uses
  that letter or digit; playback keys it does not use still play.
- `actions(ui, options, playlists)`: the current stage as a key guide (`widgets.md`), or the new playlist's name field;
  returns what a click chose.

## The pane (`show`)
Replaces Now playing (or, in the single view, the whole window). It is laid out with the same `cover_page` as Now playing
and `deskkit::page::details` (the same heading), so the cover and the title are exactly the same size and place. In the column: the title and
subtitle, the **actions** and under them the **details** (`widgets::list`, in the songs' text size).
- Album: artist, then the tags of its first song that describe the album (genre, composer, date, audio format, label, ...),
  the number of songs, the total length, when it was added, and the **Path** (its folder).
- Song: every tag of the file (title and artist are the heading), the length, when it was modified, its place in the queue,
  and the **Path**. MPD's own `Realuri` is shown as "Full path".
- `rows` tidies tags into rows: nicer names (`label`), no `00:00:00` on dates, MPD's bookkeeping fields (`Duration`, `Time`,
  the album's `Added`) left out, and several values of one tag (several composers) joined into one row.

## Which item
A page answers the request (`Prompt::answer_options`): its highlighted item when it has the keyboard, else the one that is
playing. The app then opens the pane with `Options::new(target)`.
