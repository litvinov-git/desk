# `crates/deskkit/src/lib.rs`

`deskkit`: the pieces the desktop apps share, on top of egui and FastFrame. Apps depend on it as `deskkit.workspace = true`.

- Look: `theme` (palette, shape, metrics), `file` (a theme file with live reload).
- Input and the highlight model: `input` (keys matched against egui events), `prompt` (search, sort and the highlighted item),
  `focus` (which region has the focus), `routing` (what a key event asks for, shared by the apps' `on_event`).
- Components: `widgets` (key guide, list rows, inline field), `items` (a list or a grid with the highlight built in), `grid`
  (its tiles), `image` (a picture: texture, loaded image or blank), `page` (a picture with details), `playbar`, `layout` (margins and
  the side panel).

The `gallery` crate (`docs/gallery/overview.md`) shows all of them on fake data and is navigated with the same keys. The
toolkit-free half is `deskkit-core` (`docs/deskkit-core/lib.md`).
