# `deskkit/ui/src/input.rs`

Keys and keybinds on any keyboard layout. Binds are matched against egui's **key events**, never against the typed text (which
is in the layout's own alphabet). egui-winit names a key by the layout's character when egui knows it, and by its
position on the US layout otherwise: Dvorak and AZERTY keep their letters, Russian or Greek use the positions.

- `Bind` (parsed in `keys.rs`, `keys.md`) is matched here: `Pressed::pressed(event)` wants exactly its
  modifiers; for a symbol or digit written without Shift, Shift is ignored (some layouts need it). `?` also matches Shift
  and the `/` position, because the Russian layout types a comma there. The key name is turned into an egui `Key` by
  `egui_key`.
- `movement(keys, event, prompting, typing) -> Option<Nav>`: Enter, the arrows, or the keymap's motion letters (not while a
  prompt takes letters). Left and right arrows move only while typing in a search; otherwise the app may use them (seek).
  `arrow(way)`: the arrow key of a direction. `drop_tab(raw)`: drops Tab from `raw_input_hook`.
- `plain(event, key)`: a fixed key (arrows, Enter, Esc) with no modifier.
- `typed(event)`: the Latin letter or digit pressed, for the sort list and the options.
- Space plays or pauses only if the press also **typed** a space (`input.rs`): a layout switch types nothing. That covers
  Super+Space, whose Super egui does not report.
- Super cannot be used in a bind, and Super+letter, if the compositor lets it through, looks like the letter.

- `key_event((keysym, character, evdev code), pressed, repeat, modifiers)`: the egui event of a Wayland key, for the
  clients that read Wayland themselves (the hub, the screenshot overlay): the layout's Latin character, else the US
  position.

Tests: exact modifiers, layouts, `?`, `typed`, every named key is an egui key.

Text fields (search, playlist name) read the typed text as usual, so **no bind acts while one has the keyboard**.

`plain_arrow(event)`: an arrow with no modifiers, which an app takes out of egui's events once it has used it.
