# term

A minimal Wayland terminal, and the base of a compositor-level client for Rex (Superlogical's multiplexer).

- `core/` (package `term-core`): libghostty's state (`Term`) and its drawing with `glow` (`Renderer`). It takes
  bytes and a GL context: no window, no pty, so another host can use it. Keep it that way.
- `winit/` (package `desk-term`): the windows (winit, glutin), the shells on ptys, winit keys to libghostty's,
  and the server.

It is not egui, so it takes nothing from deskkit. Its font and colours are the `[terminal]` section of the
desktop's `theme.toml`, overridden by `term.toml` (`winit/src/settings.rs`); `term-core` is given them.

libghostty comes from the `ghostty-vt` crate (a fork of `libghostty-rs`), pinned exactly: it downloads the
official libghostty-vt release by hash on the first build and builds it with Zig 0.17.

Kitty graphics: libghostty speaks the protocol and stores the images, `core/src/image.rs` reads them into the
frame and draws them. Programs may hand images over in a file or shared memory, not only in the stream. The
pty's size carries pixels, which programs need to scale a picture.

## One process or one per window
`desk-term` alone is a process with one window. `desk-term --server` stays and opens windows for
`desk-term --client`, which does it itself if there is no server. The compositor starts the server with the session
(`TERMINAL_DAEMON` in its `config.rs`) and binds the client. Both run the same `window::App`; all windows
share one GL context (`winit/src/gpu.rs`), made without a window so a server has it, the regular font and the
shaders ready. In a server nothing is freed by the process ending: closing a window must hang up its terminal
(`Pty`'s drop). Programs in a server's windows are its descendants, not the client's.

The socket and its request are `winit/src/daemon.rs`. Every launcher runs the entry's `Exec`, `desk-term --client`.
Starting that process costs about 2 to 3 ms more than a message sent from the launcher itself; measured (2026-12-17)
from a key to the keyboard being in the terminal there was no difference (about 25 ms either way), so neither the
compositor nor the hub sends the request itself.

The program is started before its window is made, at the last grid known, so that it loads meanwhile. A server
goes further and keeps a spare shell (`winit/src/spare.rs`) for the next plain window: no command, the home
directory, the same environment, zsh's files unchanged. Anything else gets a fresh shell.

## Measured against foot (`bench/`, 2026-12-17)
`bench/README.md` has the method, the data and the limits; `./bench/run_all.sh` repeats it (about 30 minutes, needs
`cctl` grants and no keyboard use). In short, on this machine with foot 1.28 at its defaults: a plain window from a
launcher is listed and drawing about 15 ms before foot's (about 7 ms against 22 ms), its shell waits for input at once
because of the spare shell (foot's about 53 ms; a fresh shell here is about as slow as foot's, so the spare is that whole
gain), and a key reaches its frame as fast as in foot (a fraction of a millisecond apart, so no claim of lower latency).
Windows sharing one process and one GL context is what Alacritty's single instance does too; nothing of that is left to
take. The spare is used only for a plain window in the home directory with the server's own environment: any other
launch gets a fresh shell. Not measured: time to pixels on the display, cold start, throughput.

Prior art for the spare shell (searched 2026-12-17, documentation and search results only, not source code): the
multiplexer psmux keeps a warm server and warm pane for new sessions and windows. No terminal emulator was found that
pre-starts a shell (WezTerm, kitty, iTerm2, Ghostty, Windows Terminal, GNOME Terminal, Zed, Warp, Fleet), which is not
proof that none does; do not call the idea new.

## For another host of `term-core`
- `Term` is neither `Send` nor `Sync`: it lives on one thread.
- While `Term::held` answers, the screen stays at the frame the hold began with (mode 2026). libghostty has no
  clock: the host ends a hold that lasts (`Term::end_hold`).
- `Renderer` needs GLES 3, draws over the current viewport, and leaves its program, texture, buffer and blending
  set.
- `Renderer::new`, the first bold or italic and the first use of a character the font lacks ask fontconfig and
  map files, on the calling thread.
