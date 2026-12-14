# `pictures`: the wallpapers

The hub's `pic`: a card (`hub::card`) with a grid (`items::grid`, `grid::cell`) of the directory's pictures, searched
by name; the one in use says "in use" and has the highlight when the grid opens. All four arrows move, also while
typing.

- Enter or a click: `Act::Set`, unless it is the one in use or one is being set.
- Only the tiles in view call `thumbnail`, so the app loads what is seen and can drop the rest; a tile without its
  picture yet is blank.
- The head's line says: setting, what went wrong (until the next key), or what is to be known (`Event::Note`, `Done`'s
  `note`; `overridden` words the case of an app with a wallpaper of its own).

States (gallery: `hub pictures …`): listing, listed, no directory or none in it, busy, failed, and `small`, a 700x400
area with a note.
