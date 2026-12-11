# `crates/core/src/mpris.rs`

The desktop's media controls (`playerctl`, media keys, panels, lock screens) through `fastframe-now-playing`. The player
appears as `org.mpris.MediaPlayer2.mpdgrid` while mpdgrid runs.

- It runs on the **backend's worker thread**, not the UI's: a window on a hidden workspace gets no frames, and the keys must
  still work. A command wakes the worker with `Cmd::Wake`.
- `update` is called at every poll; the crate sends only changes (and the position at most once a second).
- The artwork is the album folder's image, else the 1024 px thumbnail (`covers::file`).
- Offered: play, pause, play/pause, stop, next, previous, seek. Not offered: volume, shuffle, repeat, raise, quit.

## Notes
- A second instance cannot take the same bus name and runs without controls.
- With several players open, `playerctl` (without `playerctld`) picks one itself.
- Hyprland needs bindings for the media keys, such as `hl.bind("XF86AudioPlay", hl.dsp.exec_cmd("playerctl play-pause"))`.
