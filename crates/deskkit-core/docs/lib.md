# `crates/deskkit-core/src/lib.rs`

`deskkit-core`: what the desktop's apps share that needs no toolkit. The player's crates use it directly (no re-exports); `deskkit` matches
the keys against egui's events and draws.

- `keys` (`keys.md`): `Bind` and `Keymap`, the keybinds every app has (search, sort, help, view, options, motion).
- `nav`: `Direction` (up, left, down, right) and `Nav` (a move or Enter).
- `focus`: `Regions<R>`: which region is under a point and which is nearest in a direction (the focus keys). Tests.
- `search`: `fuzzy(items, query)`: the indices matching loosely, best first. Test.
- `text`: `fmt_time` (`3:07`, `1:12:30`) and `capitalized`. Tests.
