# `crates/deskkit/src/grid.rs`

The tiles of the item grid: columns that grow from a minimum so they fill the width, and a tile with a picture, a name and a
muted line under it (an album cover, an app's icon, a wallpaper). Only the rows in view are laid out (FastFrame's
`VirtualList::grid`). `items::grid` (`items.md`) is the whole grid with the highlight, Enter and clicks; these are its pieces.

- `Opts { min_side, aspect, text_h }`: the smallest picture width (180), the picture's height as a multiple of its width (1.0:
  square) and the height under it (48).
- `fit(ui, &opts) -> Fit { side, height, cols, gap, cell_h }`: the picture size and the number of columns for the width.
  `SPARE` (2 pt) is left unused: the list measures its width again inside its scroll area and could come out a hair
  narrower, which with an exact fit would drop a whole column. The cell is shortened by the gap so rows keep the pitch the
  text height was tuned for.
- `list(len, &fit)`: the scrolling grid.
- `cell(ui, &fit, highlighted, picture, name, sub) -> Response`: the picture (`image::Picture`), a stroke when highlighted,
  the name (strong) and the muted line (left out when empty), cut to fit. The response is the picture's, for the click and the
  pointer.
- `thumb_px(ui, side)`: the thumbnail size to ask for, in 128 px steps so resizing reuses cached files.
