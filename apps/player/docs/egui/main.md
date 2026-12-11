# `crates/egui/src/main.rs`

The entry point. It reads the command line and the config, then opens the window.

## What it does
1. `cli::config_or_exit()` (core): parses the arguments and loads the config. `--help` and `--version` print and exit; an
   unknown flag or extra argument prints `mpdgrid: <error>` and `Try 'mpdgrid --help'.` and exits with status 2; a bad
   config prints `config error: ...` and exits with status 1. A path given on the command line must exist; the default
   file is created on first run.
2. `eframe::run_native` with a 1100x760 window titled `mpdgrid`. In the creation closure:
   - `deskkit::theme::install` (fonts, colours, square corners),
   - the UI scale: `ui_scale` from the config, else the one saved in the state, else 1.0 (clamped to 0.5 to 4.0), applied
     with `set_zoom_factor`,
   - `App::new(Backend::spawn(cfg, repaint), &cfg, saved_state, scale, ctx)`, where `repaint` asks egui for a frame.

## Notes
- eframe is built with the **glow** (OpenGL) renderer, not wgpu (see `Cargo.toml`): wgpu's Vulkan path left the window blank
  on Hyprland until the pointer moved.
- The modules at the top are the egui half: `app`, `covers` (textures), `input`, `layout`, `pages`, `playbar`. The
  rest (`backend`, `cli`, `config`, `library`, `player`, `state`, `view`) is `mpdgrid-core`, imported under the same names.
