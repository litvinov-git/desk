# `crates/core/src/state.rs`

What the app remembers between runs, in `~/.local/state/mpdgrid/state.toml`:

- `ui_scale`: the last Ctrl +/- zoom (used only when the config sets no `ui_scale`),
- `view`: `split` or `single`.

`load()` returns the defaults if the file is missing or unreadable; `save()` ignores failures (it is only a convenience).
Unknown keys are ignored, so an old file with `layout = "..."` still loads. Test: `round_trip`.
