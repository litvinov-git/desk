# term

A minimal Wayland terminal, and the base of a compositor-level client for Rex (Superlogical's multiplexer).

- `core/` (package `term-core`): libghostty's state (`Term`) and its drawing with `glow` (`Renderer`). It takes
  bytes and a GL context: no window, no pty, so another host can use it. Keep it that way.
- `winit/` (package `desk-term`): the window (winit, glutin), the shell on a pty, winit keys to libghostty's.

It is not egui, so it takes nothing from deskkit; its colours and font size are constants for now.

libghostty comes from the `ghostty-vt` crate (a fork of `libghostty-rs`), pinned exactly: it downloads the
official libghostty-vt release by hash on the first build and builds it with Zig 0.17.

## For another host of `term-core`
- `Term` is neither `Send` nor `Sync`: it lives on one thread.
- `Renderer` needs GLES 3, draws over the current viewport, and leaves its program, texture, buffer and blending
  set.
- `Renderer::new`, the first bold or italic and the first use of a character the font lacks ask fontconfig and
  map files, on the calling thread.
