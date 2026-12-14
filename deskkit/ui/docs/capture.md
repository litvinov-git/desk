# `deskkit/ui/src/capture.rs`

The screenshot overlay's look, used by `desk-screenshot` (painted on the CPU) and the gallery ("capture overlay"); the
draft is `deskkit/mockup/drafts/capture-overlay.js`. What is chosen and what keys do is the tool's
(`screenshot/screenshot/src/select.rs`).

- `Target` (screen, window, region), `Action` (what a clicked guide entry asks for), `Binds` (`w` window, `r` region,
  `m` monitor: the overlay's own keys, next to the `Keymap`).
- `entries(binds, windows, target)`: the guide's entries, `W` Window (left out without any windows) and `R` Region
  (left out while a region is being chosen).
- `draw(ui, screen, lit, entries, palette, bar)`: a 1 pt frame in the text colour around `lit` (just outside it, along
  the screen's edge for a whole screen) and the guide, `widgets::guide`'s pills in 17 pt, at the bottom with no bar
  behind them. With `Bar::avoid` (a region being adjusted) it goes to the top when `lit` reaches under it and not under
  the top one. `Bar::shimmer` (0 to 1) is how far a light has crossed the guide's text: glyphs ahead of it are in the
  secondary colour, those under it white, those behind it as usual. The tool plays it once, over `SHIMMER` seconds, as
  the overlay opens. Returns what the pills cover and the clicked entry.
- `dim(palette)`: the window colour at 153/255, over what would not be taken; `veil(palette)`, much lighter, over a whole screen
  that would be. `shade` paints that with a painter (the
  gallery); the tool blends it once into a copy of the picture (`raster::shade`).

Specimens: "capture overlay" (a region) and "capture start" (as it opens, the light half way through the text).
