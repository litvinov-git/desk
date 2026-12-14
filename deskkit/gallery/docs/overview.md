# `deskkit/gallery`

Drafting UI without an app: the `deskkit` components on fake data, navigated with the player's keys.

```sh
just deskkit::gallery                                   # the window
just deskkit::shot "item grid" /abs/out.png 1.3 900x520   # one specimen as a PNG, headless (no window, no compositor)
just deskkit::shot window /abs/out.png 1.0 1200x700     # the whole window (sidebar and the first specimen)
cargo run --release -p gallery -- --list       # the specimens
```

## The window and its keys (`main.rs`)
Two regions, the **sidebar** (the specimens as a list) and the **page** (the specimen shown). The keys are the desktop's
`Keymap` (`deskkit/ui/docs/keys.md`), the same as in the player, and so is the routing of a key (`deskkit::routing`, `deskkit/ui/docs/routing.md`; `Gallery::on_event` applies it):
- motion keys (`i j k l`) and the arrows move the highlight of the focused region; Enter picks (the sidebar) or plays;
- Shift + a motion key moves the focus to the neighbour region; the pointer moving over a region takes it;
- `f` searches the focused list or grid, `s` opens its sort list (sidebar: alphabetical / original / invert; item grid:
  artist / title / year / invert; queue: number / random / invert), Esc closes, then drops the highlight;
- `v` switches between the split view and one region at a time; `;` opens the theme tweak panel; `?` lists the keys.
It uses `file::install_watched`, so editing `~/.config/desk/theme.toml` restyles it live. "three widths" shows the specimen
at 320, 560 and 900 pt side by side.

## Specimens (`specimens.rs`, `specimens/`)
`specimens.rs` has the table and the shared state, `specimens/` a module per card or family of screens. `ALL` holds every component, and every screen and state the apps have, named for what is shown, not for the app:
- lists and pages: **item grid** (search, sort, highlight, Enter; albums with generated covers), **item list**, **cover
  page**, **split layout**, **playbar** (a fake player: play, seek, next, previous);
- detail pane: **detail pane**, **detail empty** (nothing to add to), **detail name** (naming a playlist);
- pieces: **key guide** (a choice, actions, entries that wrap), **pair list** (details and keybinds), **search field**,
  **password field**, **pictures**, **battery**, **notes** (nothing to show, an error);
- the hub: **clock**, **system stats** (its machine panel), **hub** (the whole page), **hub keys**;
- full screens: **grant prompt**, **grant failed**, **lock screen**, **lock failed**, **capture overlay** (a region),
  **capture start**, **capture window**.

A new component or state in an app gets a specimen here, drawn by the same code (the rules in the `deskkit` skill). A
test draws every specimen at a small, a wide and a tall size. Specimens with a list or a grid have `keys` (`Keys {
prompt, sort }`) so the window can route the keys to them. Fake data and generated covers are in `fake.rs`.

## Other files
- **`tweak.rs`**: colour pickers and sliders for the palette, radius and metrics, applied as they move; Save writes the
  theme file (which every watching app then picks up), Reset goes back to the desk theme.
- **`shot.rs`**: `egui_kittest` with its wgpu renderer renders a specimen (or `window`) at a given size and
  pixels-per-point to a PNG (the fractional scales are where text sharpness differs). It renders through wgpu, not glow like
  the apps, so the pixels may differ slightly from a real window.
- Tests (`specimens.rs`: every specimen draws; `main.rs`): the focus keys, the single view, the panes and the sidebar's search and sort, driven by key events.
