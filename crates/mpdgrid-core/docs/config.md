# `crates/core/src/config.rs`

The settings: TOML at `~/.config/mpdgrid/config.toml` (or the path given on the command line). Written with commented
defaults on the first run.

## `Config`
`music_dir` (the same folder as `music_directory` in `mpd.conf`, used to find cover images; `~` is expanded),
`mpd_addr`, `ui_scale` (optional; when unset the last Ctrl +/- scale is remembered), `now_playing_scale` (Now playing's
text size relative to the albums, clamped to 0.25 to 4), `mouse_focus` (default true: the pointer focuses the panel and
highlights the item it moves over; false leaves focus to the keys, clicks still play), `now_playing_right` and
`now_playing_bottom` (default false: the split view puts Now playing on the left / top), and `keys`.

## `Keys`
The desktop's keys (`deskkit_core::keys::Keymap`, flattened into `[keys]` and reachable through `Deref`) plus the player's own.
A key alone or with modifiers: `search` (`f`), `sort` (`s`), `help` (`?`), `view` (`v`), `options` (`;`), `motion` (a list of four:
up, left, down, right, `i j k l`; `motions()` pairs them with their `Direction`, `focus()` does the same with Shift added), `next`/`previous` (`n`/`p`). Each is parsed into a
`deskkit_core::keys::Bind`. `check` rejects two equal binds (the Shift + motion ones included)
and the keys already in use (`TAKEN`: the fixed keys, Ctrl zoom, Ctrl+C/X/V). The arrows (left and right seek), Enter, Esc, Space and the letters inside the sort list and the options are fixed.

## Behaviour
- Unknown keys are ignored, so old configs (with the removed `layouts` list, or `up`, `focus_left`, ...) still load; those
  settings no longer do anything.
- `dirs()` returns the config/state/cache folders from `fastframe-dirs` (`~/.config/mpdgrid`, `~/.local/state/mpdgrid`,
  `~/.cache/mpdgrid` on Linux). `state.rs` and `covers.rs` use it too (`fastframe-dirs` has no toolkit in it).
- An explicit path that does not exist is an error; the default path is created if missing.
- `dirs` (the crate) is still used for the default music folder and `~` expansion.
- Tests: the default file parses and is valid; key checks; an old config with `layouts` loads.
