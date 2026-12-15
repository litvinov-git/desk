# Files: TODO

- **Important, fix soon: `desk-files` spins when its terminal goes away** (seen 2026-12-14). Two instances were left
  orphaned with deleted ptys, each busy on up to a whole core for many minutes; `SIGTERM` did not end them, only
  `SIGKILL`. Likely cause, not confirmed: `SIGHUP` and `SIGTERM` only set a flag (`tui/src/main.rs`, the signal setup),
  and `event::poll` does not return on a hung-up terminal, so the flag is never looked at. Reproduce in a private tmux
  server, fix, and check that closing the terminal ends the process.

A graphical file manager on `files-core`: [../TODO.md](../TODO.md). What the terminal one does not do: "Limits" in
[README](README.md).
