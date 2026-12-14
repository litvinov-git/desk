# `deskkit/ui/src/theme.rs`

The look shared by the desktop apps. An app calls `install(ctx, &Theme::desk())` once at start (it may call it again to
restyle live).

- **`Palette`**: the colours (`window`, `panel`, `surface`, `surface_hover`, `surface_active`, `outline`, `text`,
  `secondary`, `accent`, `accent_hover`, `on_accent`). `Palette::desk()` is black and greys, made of the `oled` colours. Given to FastFrame as
  `BaseColors`, which also feeds egui's own visuals.
- **`Theme`**: a name, a palette and the corner radius (8; 0: square corners everywhere). `Theme::desk()` is the default.
  `radius(ctx)` reads it, `rounder(ctx, more)` is a cover's. `apply` also sets egui's `active` and `hovered`
  fills to `surface` and `surface_hover`, solid: the marked row and the highlighted one.
- **Fonts**: `fastframe_fonts::FontSetup` (the platform's UI font plus installed fallbacks for other scripts), rendered with
  the desktop's hinting and anti-aliasing from `fastframe_text::detect()`. Finding the fallbacks reads every installed
  font (over 100 ms); `install_latin` leaves them out, for a screen that shows only the desktop's own words and must be
  up at once (the screenshot overlay).
- FastFrame's inputs type in the body size, like the rest of the text. The theme is forced dark.

- **`Metrics`**: `line_h` (a key guide's line, 28), `gap` (between its entries, 20), `row` (a list row as a multiple of its
  text size, 2.0), `title` (a title as a multiple of the body size, 1.2). `apply` stores them on the context;
  `metrics(ctx)` reads them.
- `install(ctx, theme)` sets the fonts and calls `apply`; `apply(ctx, theme)` alone restyles a running app (colours,
  shape, metrics; not the fonts).
- A theme file (`file.rs`, `deskkit/ui/docs/file.md`) and the gallery's tweak panel feed `apply`.
- `oled`: the colours of the OLED Firefox theme, which `Palette::desk()` is made of; the lock's black ground is its
  `GROUND`. Weights of the interface font are named by `weighted(ctx, weight)`.
