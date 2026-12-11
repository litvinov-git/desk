# `crates/core/src/backend/mpd.rs`

MPD as a `Source`. The only code that uses the `mpd` crate or speaks MPD's protocol.

## What it does
- `library`: `listall` returns only file paths, so files are grouped by folder; one `lsinfo` per folder gives its songs and
  lengths. `library::album` turns that into an `Album`.
- `status`, `queue`, `playlists`: MPD's, in the app's types (`player.md`). A queue entry's `id` is MPD's song id.
- `run`: one command. `Order` moves songs one by one (`shift` by id) until the queue matches. `Playlist` ignores MPD's
  refusal of a name instead of dropping the connection. `Play` resumes a paused song rather than restarting it.
- `art`: `readpicture`, else `albumart`.

## Gotchas
- The `mpd` crate takes a `Song` where a path is meant (`at`).
- It has no `readpicture`, so `binary` talks to MPD over a raw TCP connection. It sets `TCP_NODELAY`, asks for 1 MiB chunks
  (`binarylimit`) and writes each request in one go: without these, each cover took 1 to 4 seconds.
