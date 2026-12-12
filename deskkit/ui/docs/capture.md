# `deskkit/ui/src/capture.rs`

The screenshot overlay's look, used by `desk-screenshot` (painted on the CPU) and the gallery ("capture overlay"); the
draft is `deskkit/mockup/drafts/capture-overlay.js`. What is chosen and what keys do is the tool's
(`screenshot/screenshot/src/select.rs`).

- `Target` (screen, window, region), `Action` (what a clicked guide entry asks for), `Binds` (`w` window, `r` region:
  the overlay's own keys, next to the `Keymap`).
- `entries(keys, binds, target, windows, monitors)`: the guide's entries for a target. "Window" is left out without a
  window, "Monitor" with one monitor.
- `draw(ui, screen, lit, entries, palette)`: a 1 pt frame in the text colour around `lit` (just outside it, along the
  screen's edge for a whole screen) and the guide's bar, a `panel` strip with `widgets::guide`. The bar is at the bottom;
  it goes to the top when `lit` reaches under it and not under the top one. Returns the bar and the clicked entry.
- `dim(palette)`: the window colour at 153/255, over what would not be taken. `shade` paints that with a painter (the
  gallery); the tool blends it once into a copy of the picture (`raster::shade`).
