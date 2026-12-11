# `crates/core/src/player.rs`

The app's own types, which the UI and the media controls use instead of any backend's.

- `Track`: a song in the queue or the library: `id` (the queue entry), `file`, title, artist, other `tags`, duration,
  `modified`. `name()` is the title or the file name, `tag(name)` ignores case, `dir()` is its folder.
- `Status`: `playback` (`Playing`, `Paused`, `Stopped`), `song` (queue position), `elapsed`, `duration`, `queue_version`
  (a backend must change it whenever the queue changes: that is when the queue is read again).
- `Cmd`: `PlayAlbum(files)`, `PlayPos(pos)`, `Play`, `Pause`, `Toggle`, `Stop`, `Next`, `Prev`, `Seek(secs)`,
  `Queue(files)`, `Playlist(name, files)`, `Order(ids)`, and `Wake`, which only wakes the worker.
