# `deskkit/ui/src/page.rs`

A page with a cover: the cover, a heading under it and the details beside or below, as Now playing and the options pane lay
them out.

- `cover_page(ui, image, details)`: in a wide pane the cover is on the left and the details fill the rest, in a tall one the
  cover is on top. `image(ui, side)` draws the cover at the side it is given. A tall pane's cover shrinks to keep
  `BELOW_COVER` points under it, but not below 30% of the height (`tall_cover(width, height)`, which `layout.rs` fits the
  side panel to).
- `cover(ui, picture, side, sense)`: a square picture (`image::Picture`, a texture or `Option<&TextureHandle>`).
- `text_size(ui, scale)`: the size of the text under the cover: the body size times the page's scale.
- `heading(ui, scale, title, subtitle)`: the centred title (`Metrics::title` times the body size, growing with the column's
  width) and a muted subtitle.

`list_heading` is the heading over a list (the queue); `details` is a detail pane under its picture: heading, the
actions the app passes (a key guide, a field, a note), and the pairs as a list.
