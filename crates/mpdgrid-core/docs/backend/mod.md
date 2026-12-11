# `crates/core/src/backend/mod.rs`

The player behind the UI, on a worker thread. The UI reads `Shared` and sends `Cmd`s (`player.md`); it never blocks on the
network and does not know which player it is.

## Changing the backend
`Source` is the whole interface: `library`, `playlists`, `status`, `queue`, `run(cmd)`. Implement it in a file beside
`mpd.rs`, then pick it in the two functions that name MPD: `connect` (the `Source`) and `art` (the picture embedded in a
track, for `covers`). Any error from a `Source` means "connect again".

Still MPD-shaped, to look at for a second backend: the config's `mpd_addr` and `music_dir`, albums being folders with a
cover image on disk, and queue reordering and stored playlists being assumed to exist.

## Types
- `Shared`: `albums` (`Arc<Vec<Album>>`, loaded once per connection), `queue`, `playlists` (names), `status`, `error`.
- `Backend`: `shared` and the command sender. `Backend::spawn(cfg, wake)` starts the thread (`wake` is called when a frame is due); `Backend::with_source` does the same on any `Source`, with or without the media controls (the tests use a fake player); `send(cmd)` queues a command.

## The worker
It starts the media controls (`mpris.md`), then runs `session` after `session`: connect, load the library and the stored
playlists, then loop: poll `status`, update the media controls, wait up to 300 ms for a command, and run it together with
what the media keys asked for. Polling comes **before** the wait so the first status arrives immediately.

**A repaint is asked for only when something changed** (the status, and so the queue; the playlists; the error), so a paused
or stopped player costs no redraws. While playing, the elapsed time changes at every poll.

On an error the error is published, and it reconnects after 2 s.

## Notes
- The library is **not** refreshed while connected (a rescan needs a restart).
- Stored playlists are re-read after every `Playlist` command.
- egui only: a test that asks for repaints must do it from the UI's frame: a request made in `raw_input_hook` is dropped.
