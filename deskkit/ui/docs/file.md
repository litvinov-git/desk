# `deskkit/ui/src/file.rs`

A theme in a TOML file, shared by the apps: `~/.config/desk/theme.toml` (`default_path()`).

- Every key is optional; what is left out is the desk theme's. Colours are `"#rrggbb"`. Sections: `[palette]`, `[metrics]`,
  and `radius`, `name` at the top. `save` writes the whole theme and keeps the file's other keys.
- The same file has the desktop's wallpaper (`wallpaper`, `blur`, `dim`, top-level, read by the `wallpaper` crate, not by
  this module).
- `load(path)`: a missing file is the desk theme; a file that does not parse is an error naming the file and the reason.
- `watch(ctx, path)`: a thread looks at the file's modification time every 300 ms and calls `theme::apply` when it
  changes (which asks for a frame; an idle app does not redraw otherwise). A bad file keeps the current look and prints the
  error to stderr.
- `install_watched(ctx)`: `theme::install` with the file's theme plus the watcher. The apps call this at start.
