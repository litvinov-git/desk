# files: the file manager

A terminal file manager after broot (MIT, https://github.com/Canop/broot: behaviour followed, no code copied), made
simpler: one directory as a list (depth 1, hidden files always), broot's verbs, selection by typed labels. The user
likes broot but not the quirks of its input, and wants range selection. Keys, labels and verbs: `README.md`.

- `core/` (package `files-core`, no UI): listing, labels, the input line, verbs, config, file operations, and
  `session.rs` (with `session/`: moving, marks, verbs, operations), which holds what is shown and turns input into `Effect`s. A GUI file manager is to reuse it, so
  behaviour goes here and a frontend only draws, edits the line and runs programs.
- `tui/` (package and binary `desk-files`): crossterm and ratatui. It draws on `/dev/tty`.
- `resources/`: the `fm` shell function, the example config, the desktop entry.

## Rules that hold

- No surprises in input: Esc undoes one step and never quits; typed characters are never commands (binds need ctrl, alt
  or a function key; the one exception is `?` on an empty line); pasting runs nothing.
- What is lit is what a verb takes. A selection with any mistake in it runs nothing. Verbs that destroy are not guessed
  from a prefix; `rm` asks and only `y` is yes.
- Labels name the list as it is on screen: if the list changes under typed labels, they are dropped.
- Operations never overwrite, never follow a link to delete or copy, and check the whole selection before the first
  file is touched (`ops.rs`, `session::destinations`).
- Names are bytes (`OsString`) everywhere; `listing::printable` is the only way to the screen. No shell reads a verb's
  command except `run_in_parent_shell`, whose filled values are quoted.

## Testing

Only in temporary directories. Unit tests cover core and the keys (`tui/src/app.rs`); for the whole program use a
private tmux server (`tmux -S <socket> -f <conf with escape-time 0>`) with its own `HOME` and `XDG_DATA_HOME` (the
trash), and `opener = "false"` in that config so nothing is opened on the screen. `just files::check`.

## Open

- **Important, fix soon: `desk-files` spins when its terminal goes away** (seen 2026-12-14). Two instances were left
  orphaned with deleted ptys, each busy on up to a whole core for many minutes; `SIGTERM` did not end them, only
  `SIGKILL`. Likely cause, not confirmed: `SIGHUP` and `SIGTERM` only set a flag (`tui/src/main.rs`, the signal setup),
  and `event::poll` does not return on a hung-up terminal, so the flag is never looked at. Reproduce in a private tmux
  server, fix, and check that closing the terminal ends the process.
