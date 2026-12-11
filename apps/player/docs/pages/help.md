# `crates/egui/src/pages/help.rs`

The keybinds (`?`), as a pane that takes Now playing's place (or, in the single view, the whole window), like the options.

- `show(ui, keys, np_scale)`: a `widgets::list` with no heading, each action with its key (muted) at the right, in the same
  text size as the options pane's details. The four motion keys share a row, and so do the Shift + motion ones.
- The help key or Esc closes it. While it is open only the playback keys also act.
