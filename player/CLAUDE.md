# mpdgrid

A small, album-focused **MPD frontend** (a client, not a daemon) in Rust: egui + FastFrame (fastframe.dev, an egui add-on),
TOML config. Built for one person's own use, on Linux (the user's own compositor; it was Hyprland). Lives in the desk monorepo (`git@github.com:litvinov-git/desk.git`) as `player/` (it was the repo `litvinov-git/mpdgrid`; its history is kept), branch `main`.

Read this file first, then `UI.md` (what every UI element should be like) before any UI change, then `<crate>/docs/<file>.md` for the file you are touching (one doc per source file, mirroring that crate's `src/`).
`ROADMAP.md` says what comes next: now fonts/cosmetics, next playlists, later other backends.
The egui version on `main` is the maintained one; the `qt`, `slint` and `gpui` branches are frozen and stayed in the old `mpdgrid` repo, not in the monorepo (`BENCHMARKS.md` compares them).
Crates (one Cargo workspace for the whole desk repo): `player/core` (package `mpdgrid-core`, no toolkit: backend, library,
config, state, covers loader, media controls) and `player/egui` (package and binary `mpdgrid`). Another toolkit is another
crate that uses the core. Shared with the other desktop apps, in `deskkit/ui` (package `deskkit`): egui + FastFrame pieces
(keymap and `Bind`, directions, focus regions, fuzzy search, theme with a live-reloaded file, key matching, the highlight
model `prompt`, `routing` (what a key event asks for), widgets, `items` (a list or a grid with the highlight built in), the
grid tiles, `image`, the cover page, the playbar, layout); `deskkit/gallery` shows them on fake data (navigated with the
player's keys, a theme tweak panel, headless screenshots). A change to a `deskkit` module is a change to every app, so check
the lock screen (`lock/`) and the hub (`hub/`) too when it affects the look. Paths in this file and in the docs are relative to the repository
root unless they start with a crate directory name; `<crate>/docs/` is that crate's docs, `docs/architecture.html` and the
other `*.md` files here are the player's.

## Build, run, test
```sh
# from the repository root (~/desk)
just player::check             # fmt, clippy -D warnings, tests, rustdoc -D warnings for the player crates: run it before saying a change is done
just check                     # the same for the whole workspace (do this when you touched deskkit)
just player::build             # release binary: target/release/mpdgrid (cargo, capped and niced like the checks)
cargo run --release -p mpdgrid # needs a running MPD (default 127.0.0.1:6600)
cargo fmt --all                # root rustfmt.toml: 120 columns, compact style
```
- Needs Rust 1.98+ (FastFrame). FastFrame is not on crates.io: git dependencies pinned to tag `v0.20.0`
  (`fastframe-ui`, `-fonts`, `-dirs`, `-scroll`, `-text`, `-now-playing`).
- Installed as a local pacman package, like the compositor: `just player::install` (builds `pkg/PKGBUILD`, then `sudo pacman -U`; `resources/mpdgrid.desktop` is the launcher). Give the user the command, do not run it. The binary is then `/usr/bin/mpdgrid`; a plain `just player::build` is enough to try a change (`target/release/mpdgrid`).
- Files: config `~/.config/mpdgrid/config.toml` (created on first run, commented), state `~/.local/state/mpdgrid/state.toml`
  (`ui_scale`, `view`), cover cache `~/.cache/mpdgrid/covers/`.
- CLI: `mpdgrid [CONFIG] [--help|-h] [--version|-V]`; unknown flags are rejected.

## What it does
- **Albums**: a grid of every album (a folder of the MPD library) with cover, name and artist. Sort (`s`), fuzzy search (`f`).
- **Now playing**: the playing album's cover and the **queue** (not a stored playlist). Sort (`s`), fuzzy search (`f`).
- The split view's sides can be swapped (config `now_playing_right`, `now_playing_bottom`); Now playing's panel shrinks to
  fit its cover (`layout.rs`).
- **Playbar** at the bottom of everything: progress line (the bar's top edge, click/drag to seek), prev/play-pause/next,
  song name, time. Clicking the bar switches the focus.
- **Options** (`;`): a pane that replaces Now playing, with the cover, the options (on top) and a list of the item's details
  (every tag, length, added, path) for the highlighted album or song (or the playing one when nothing is highlighted): `A` add to a stored playlist (pick 1 to 9), `Q` queue, `N` new playlist.
- **Keybinds list** (`?`), a pane that replaces Now playing, laid out like the options pane.
- **Media controls** (MPRIS): `playerctl`, media keys and panels see and control the player, also while the window is hidden.

### Layout model: view, focus, item
- `View` (`v`): `Split` (Now playing left or top, or right or bottom by config; albums the rest) or `Single` (one page). Remembered.
- `Focus`: which page the keys act on, **always one of the two**; Shift+motion keys or the pointer moving over a panel changes it (not while a search is typed). In the
  single view also the page shown.
- `Prompt::item`: whether that page has a highlighted item (each page its own). **Esc** closes what is open, then drops it; a
  move key or the search brings it back. There is **one** highlight for keys and pointer, drawn as hover: the pointer moving
  over an item takes it (`Prompt::point`; config `mouse_focus = false` turns the pointer's part off). With a song absent only
  the albums exist.

### Keys
Binds match **key events**, not typed text (egui: `deskkit::input`; the bind itself is `keys.rs` in `deskkit`), so they work on any layout; no bind acts in a
text field. A search takes two Esc: leave the field, then close. Modifiers must match exactly. Configurable (`[keys]` in the config, a key or a combo like `ctrl+f`): `search f`, `sort s`, `help ?`, `view v`, `options ;`,
`motion [i j k l]` (up, left, down, right; with Shift: focus that way), `next n`, `previous p`. Tab does nothing. Fixed: arrows (left/right seek), Enter (play the highlighted), Esc, Space (play/pause), Ctrl +/- (zoom,
remembered). Sort letters: albums `a t y n r` (artist, title, year, new, random) and `i` invert; queue `n r i` (number, random, invert;
these **really reorder MPD's queue**). Options letters: `a q n`. In a text field (search, playlist name) only the arrow keys and
Enter/Esc act; letters type.

## Architecture (`docs/` has the detail)
```
player/core    (no toolkit)                              player/egui    (the app: binary `mpdgrid`)
  backend: worker thread (polls a Source, runs Cmds,       main.rs ── cli, config ── eframe::run_native ── app::App
           serves mpris::Media) ◄── Cmd channel ──────────  App.ui(): snapshot of backend::Shared ──► Env ──►
  backend/mpd.rs: the Source for MPD                          input (on_event) ──► playbar + pages ──► options
  player.rs: Track, Status, Cmd   library.rs: albums, sort    layout.rs: margins, side and size of the Now playing panel
  covers.rs: Loader (threads + disk cache)                    covers.rs: textures; deskkit::input: key events vs Bind
                                                              deskkit::prompt: highlight, search, sort (pages hold a Prompt<Target>)
  config.rs, keys.rs (Bind), state.rs, cli.rs, view.rs        pages/albums, pages/now_playing: both use pages/prompt::Prompt
                                                              deskkit::{routing,widgets,items,grid,image,page,playbar,layout}: key guide and two-column list (sort, options, help)
                                                              pages/options: Options state machine + the pane
```
- The UI never blocks on the network: `Backend` publishes `Shared` (albums, queue, status, playlists, error) and takes `Cmd`s.
- **Only `backend/mpd.rs` knows MPD.** Everything else uses `player.rs`; do not let the `mpd` crate back out.
- A frame (`wake`) is asked for only when something changed; keep it that way (an idle player must not redraw).
- The library is loaded once per connection: albums are **folders** (tags of each folder's first file). Not refreshed live.
- Both pages hold a `Prompt`, so search/sort/move behave the same; a page answers an options request with a `Target`; the app
  owns the open `Options` (so the pane can replace Now playing).
- Covers: the core's `covers::Loader` queues LIFO jobs (4 workers) and caches thumbnails on disk; the UI crate turns the finished
  pictures into its own textures (egui: `covers::Covers::get`).
- Tests: the core is tested without MPD through a fake `Source` (`Backend::with_source`, in `backend/mod.rs` tests). Put new
  logic that does not need a toolkit in the core.

## Conventions
- Minimal, modular, commented code; `///` on every item, `//!` on every module; keep clippy at zero; run `just player::check` (it includes the format check).
- Prefer FastFrame components over hand-drawn egui when they fit (Button/ButtonGroup, Slider, Scrollable, VirtualList,
  Input, DescriptionList, Dialog). Hand-drawn on purpose: the prev/play/next icons (FastFrame has
  no skip icons), `Separator` was not used (1 pt, no thickness), queue rows (`List` has fixed typography and its own state).
- The desktop's look (`deskkit::theme`): black, round corners, system fonts, a plate behind inputs, no boxes; a thin
  line between the two pages.
- Update `<crate>/docs/<file>.md`, `UI.md` and this file when behaviour changes. `README.md` is the public face; keep its claims true (see below).

## Working with the user (important)
- **Commit and push only when asked**, and never add Claude as co-author (the root `CLAUDE.md` has the rule).
- **Their MPD is real.** Tests that play an album (`Enter` on the grid), queue songs or create playlists change their queue and
  playback. Record `mpc playlist -f '%file%'` and `mpc current` first and restore after (`mpc clear`, `mpc add`, `mpc play N`);
  delete test playlists (`mpc rm`). Enter on the grid replaces the queue.
- **Screenshots**: capture only the app's own window with `grim -g "x,y WxH" /absolute/path.png` (get the geometry from
  `hyprctl activewindow -j` and check the class is `mpdgrid`). Never full-screen captures (private windows). Use **absolute
  paths** (a relative path once left a stray PNG in the repo). Keep `/tmp/claude-1000/...` for scratch files.
- They iterate visually and are exact about spacing and fonts: verify a UI change by looking at it, and say plainly what you
  could not verify.
- They do not want features or text beyond what they asked for; propose, then do.

## Drafting and testing the UI
- **No compositor tooling**: the user moved to their own compositor, so the `hyprctl` recipes below do not work (kept for
  reference). Draft and check widgets in `deskkit/gallery` (`just deskkit::gallery`; `just deskkit::shot NAME /abs/out.png [scale] [WxH]` renders a
  specimen headless to a PNG you can look at, at any scale). Tune colours and spacing live through
  `~/.config/desk/theme.toml` (reloaded while running) or the gallery's tweak panel. A change to a page of an app (not a
  `deskkit` widget) cannot be seen headless: say so.

### Old Hyprland recipes (do not work on the user's own compositor)
- Launch: `hyprctl dispatch 'hl.dsp.exec_cmd("/home/vlitvinov/desk/target/release/mpdgrid")'` (the config is Lua; the old
  `hyprctl dispatch exec` syntax and `sendshortcut` do not work on 0.57).
- Keys: `hyprctl dispatch 'hl.dsp.send_shortcut({ mods = "", key = "semicolon", window = "class:mpdgrid" })'` (`SHIFT` for `?`:
  `mods="SHIFT", key="slash"`). Sleep about 0.5 s between keys. Binds match the key event; text fields read the typed text.
- State: `mpc status`, `mpc playlist`, `mpc current -f '%position% %title%'`, `mpc lsplaylists`.
- Frame-callback stalls: `WAYLAND_DEBUG=1`; frames should be answered within about 20 ms (the Vulkan path was not, see below).
- Sequence pitfalls: Esc only drops the highlight (a page always has the focus); Shift with a motion key picks the page.

## Decisions and gotchas learned
- **Renderer**: eframe with **glow** (`default-features = false`, features `glow wayland x11 default_fonts clipboard accesskit`).
  eframe's default wgpu/Vulkan path on this machine (Intel + Hyprland) stopped getting frame callbacks after the first frame, so the
  window stayed blank until the pointer moved. FastFrame's own apps use glow too.
- **egui layout**: `allocate_ui` inherits the parent's layout direction (wrap in `ui.vertical`) and only keeps the size used (set a
  min size); `ui.put` moves the cursor, `ui.new_child` does not (use it for overlays); `scope_builder` reserves its rect in the
  parent. Side/top panels have 8x2 inner margins, central panels 8x8. Negative `add_space` is ignored.
- **FastFrame**: `VirtualList::grid` has one gap for rows and columns and left-aligns cells; `Slider` track is 24 pt, bar 6 pt;
  `Command`'s fuzzy matcher is private (we use `nucleo-matcher`).
- **mpd crate**: `listall` returns only paths; paths must be wrapped in `Song` (`backend/mpd.rs: at`); no `readpicture` (raw
  TCP in `binary` there); `shift` moves by position or id; `pl_push` creates a playlist.
- **Startup**: poll MPD status *before* waiting for commands; cover thumbnails are cached on disk; `fastframe_text::detect()`
  costs about 1.5 ms. First window about 110 to 120 ms with a warm cache.
- NVIDIA user-space libraries get loaded by libglvnd even with the card off (about 70 MB resident, 15 MB private); private memory of
  the app itself is about 28 to 43 MB.
  `__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json` avoids it (not applied by default).

## Known gaps and ideas
- Library is not refreshed while running; albums are folders (multi-disc folders become several albums); only the first 9 stored
  playlists are reachable in "add to"; a playlist name MPD refuses is ignored silently.
- Not verified by hand: the options pane in the single view with no song playing.
- Planned and wished-for work (playlists, other backends, an Android build, a desktop icon, whole rows in the
  grid) is in `ROADMAP.md`.

## History
See `git log`. In outline: grid and queue, FastFrame components, the focus/view model, the options pane, the `Source`
backend and MPRIS, one highlight for keys and pointer, layout polish and `UI.md`, then layout-independent keys with
combos and the `input` module.
