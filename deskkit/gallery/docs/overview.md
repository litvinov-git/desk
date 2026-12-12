# `deskkit/gallery`

Drafting UI without an app: the `deskkit` components on fake data, navigated with the player's keys.

```sh
just deskkit::gallery                                   # the window
just deskkit::shot "album grid" /abs/out.png 1.3 900x520   # one specimen as a PNG, headless (no window, no compositor)
just deskkit::shot window /abs/out.png 1.0 1200x700     # the whole window (sidebar and the first specimen)
cargo run --release -p gallery -- --list       # the specimens
```

## The window and its keys (`main.rs`)
Two regions, the **sidebar** (the specimens as a list) and the **page** (the specimen shown). The keys are the desktop's
`Keymap` (`deskkit/ui/docs/keys.md`), the same as in the player, and so is the routing of a key (`deskkit::routing`, `deskkit/ui/docs/routing.md`; `Gallery::on_event` applies it):
- motion keys (`i j k l`) and the arrows move the highlight of the focused region; Enter picks (the sidebar) or plays;
- Shift + a motion key moves the focus to the neighbour region; the pointer moving over a region takes it;
- `f` searches the focused list or grid, `s` opens its sort list (sidebar: alphabetical / original / invert; album grid:
  artist / title / year / invert; queue: number / random / invert), Esc closes, then drops the highlight;
- `v` switches between the split view and one region at a time; `;` opens the theme tweak panel; `?` lists the keys.
It uses `file::install_watched`, so editing `~/.config/desk/theme.toml` restyles it live. "three widths" shows the specimen
at 320, 560 and 900 pt side by side.

## Specimens (`specimens.rs`)
`ALL`, named for the component, not for the player: **item grid** (search, sort, highlight, Enter, tiles that fill the width;
here albums with generated covers, an app launcher's icons would be the same code), **cover page** (a picture and a list with a
heading), **split layout** (side panel and grid as the player lays them out), **detail pane**, **item list**, **playbar** (a fake player:
play, seek, next, previous), **key guide** (a choice, actions, many entries that wrap: all one component), **pair list**
(details and keybinds: one component) **search field**, and the hub: **clock**, **system stats** and **hub**, its whole page (clock, search or sort, app tiles, stats; `deskkit::hub`), and **capture overlay** (the screenshot tool choosing a
region over a stand-in picture; `deskkit::capture`). Specimens with a list or a grid have `keys` (`Keys { prompt,
sort }`) so the window can route the keys to them; they use the same code as the player's pages (`items`, `Prompt`, `grid`,
`page`, `numbered_row`). Fake data and generated covers are in `fake.rs`.

## Other files
- **`tweak.rs`**: colour pickers and sliders for the palette, radius and metrics, applied as they move; Save writes the
  theme file (which every watching app then picks up), Reset goes back to the desk theme.
- **`shot.rs`**: `egui_kittest` with its wgpu renderer renders a specimen (or `window`) at a given size and
  pixels-per-point to a PNG (the fractional scales are where text sharpness differs). It renders through wgpu, not glow like
  the apps, so the pixels may differ slightly from a real window.
- Tests (`main.rs`): the focus keys, the single view, the panes and the sidebar's search and sort, driven by key events.
