# Overview

`hub` is a daemon: one process, one background layer surface per output, drawn with egui (deskkit's look) through
EGL. Source in `hub/src/`:

| File | Role | Knows Wayland? |
|---|---|---|
| `main.rs` | flags, `hub wallpaper`, the per-display single-instance lock (`$XDG_RUNTIME_DIR/hub-<display>.lock`) | no |
| `apps.rs` | XDG desktop entries (all `applications` dirs, `Exec` field codes, `OnlyShowIn`, `NoDisplay`; entries whose `TryExec` or `Exec` program is not installed are left out), search with `deskkit::search` (name x4 and abbreviatable; keywords x2, description, id as written), launching, typed commands | no |
| `icons.rs` | freedesktop icon theme lookup (`index.theme` directories and `Inherits`, then `hicolor`, then `pixmaps`), PNG (`png`) and SVG (`resvg`) decoding | no |
| `paper.rs` | `hub.toml`: a thread that follows it (the wallpaper, `processes`; `background_stats` for the card) and has the pictures prepared (`hub wallpaper`, the `wallpaper` crate), and the texture for each screen size | no |
| `usage.rs` | how often each application was launched from the hub | no |
| `mini.rs`, `wl/mini.rs` | the mini hub, the card over the windows (`mini.md`): the socket that `hub mini` and the compositor write to, the focused monitor, the connection, following the lock; its surfaces | `wl/mini.rs` |
| `notifs.rs`, `notifs/` | the seam for the notification center: `Source` (poll, ask, wanted), `Offline`, a `Fake` for tests; `daemon.rs` the source over `desk-notify`'s socket (a reader and an actor thread, inotify to wait for the socket, pictures, the model), `said.rs` the cards' times and day groups (`notifications.md`) | no |
| `ui.rs` | the egui side: the columns, the focus between them, launching and ending processes, using `deskkit` (`focus`, `hub`, `items`, `monitor`, `prompt`, `routing`, `system`, `tasks`) | no |
| `menu.rs` | what takes the apps' place (`Pane`, the table of the menu's widgets), and what is done outside: the screenshot, the lock, the power | no |
| `tools/` | one module per tool: a `deskkit` card with its backend, behind the `Tool` trait; the backend is held in a `Link`, which starts it only on the running hub and in tests notes what was asked | no |
| `net.rs`, `net/` | the network tool's backend: NetworkManager over D-Bus, a thread that lives while the tool is shown (`network.md`) | no |
| `memory.rs` | reads the processes' shares of the memory (PSS) on a thread per reading, while their list is shown: every 4 s, or 10 s with the libraries apart | no |
| `audio.rs` | the sound, through `pactl`: the sound settings' backend (defaults, volumes, mute, the cards' profiles; a thread that lives while its list is shown) and the volumes of the two devices in use | no |
| `status.rs`, `status/wifi.rs` | Wi-Fi (nl80211), Bluetooth (sysfs, rfkill, BlueZ over D-Bus), volume (through `audio.rs`), screen brightness, read on their own thread | no |
| `pages.rs` | lets go of LLVM's code, which Mesa links in and the Intel driver never runs, once drawing has started | no |
| `zoom.rs` | the Ctrl +/- zoom: kept in `$XDG_STATE_HOME/hub/zoom`, pointer input divided by it | no |
| `input.rs` | Wayland key events as egui events | keysyms |
| `wl.rs` | smithay-client-toolkit: layer surfaces, seat, EGL (glutin) and `egui_glow`, the event loop | yes |

## Behaviour

- The surface is `Layer::Background`, anchored on all sides, exclusive zone -1 (the whole output, under panels),
  keyboard interactivity `OnDemand`, namespace `hub`. The compositor decides when it has the keyboard (see
  `compositor/docs/architecture.md`, "The hub"). When it gets the keyboard the search is cleared and being typed, and the
  first application is highlighted.
- The page is three columns (`deskkit::hub::columns`): the time and the machine (`deskkit::monitor`), the
  applications as a list (icon, name, what it is) and the processes (`deskkit::tasks`). The look is the hub's own
  (`design.md`). The processes' column is there only with `processes = true` in `hub.toml` (off by default); without it the
  apps stay in the middle and the keys list leaves the processes' keys out. It is looked at with the wallpaper, so a change shows without a restart.
- Space, with nothing searched for in the list that has the keys, shows the hub's actions in the apps' place
  (`deskkit/ui/docs/menu.md`), and puts them away again; otherwise it types. Esc with nothing typed goes back to the apps,
  and a shown hub always starts on them. `screen` runs `desk-screenshot` on the screen as it is (the hub included: the
  compositor has no command to bring hidden windows back first); `lock` asks the compositor over its socket, else runs
  `desk-lock`; `logout` ends the
  session (`loginctl terminate-session`), which brings the login manager back; `reboot` and `shut` are `systemctl reboot` / `poweroff` (elogind: `loginctl`), with no further question.
- Brightness, volume and microphone are sliders. A change goes to the status thread: `pactl`, and logind's
  `SetBrightness` (never under 1%), then everything is read again.
- Apps and processes each have their own search, sort and highlight, with the desktop's keys (default `Keymap`): `f`
  searches, `s` sorts, `i j k l` and the arrows move, Esc unwinds a step at a time. The focus starts on the apps, and both
  searches are typed into from the start (their fields appear with the first letter or `f`): the column that has the focus is typed into. Shift + `j` / `l` moves it (also while typing), and so
  does a click, or the pointer while nothing is typed. `?` shows the keys in the machine's place.
- A search whose first word is a program (in `PATH`, or a path) also lists it as a command, run with `sh -c` when
  picked: first unless some application's name starts with what is typed, else last. Its output is not shown; a
  terminal program needs its terminal typed too. Commands are not counted or remembered.
- The wallpaper is looked at every 2 s while the hub is visible, so a change in `theme.toml` or `hub.toml` shows without a restart.
  After a monitor is added or changes size, run `hub wallpaper`; until then the largest picture is scaled over it.
- Apps: sorted by use (the default), name or newest (`s` then `o`, "Often": the most launched from the hub first, counted in
  `$XDG_STATE_HOME/hub/launches`), `i` inverts. Enter or a click launches and closes the search. "New" is by the
  desktop file's status change time (when it was installed). Tab does nothing. The compositor brings the windows back when
  the new window appears. `Exec` runs through `sh -c '{ ... ; } &'` so the hub never collects zombies. `Terminal=true`
  apps run with `$TERMINAL -e` (xterm if unset).
- Processes: listed by memory (the default) or CPU (`s` then `c` or `m`, or a click on the column's glyph; kept while the hub runs).
  Memory is PSS (shared pages divided among those that have them), except for other users' processes, which show their
  resident memory. `s` then `l` lists the shared libraries apart (`deskkit/ui/docs/tasks.md`).
  Enter or a click, then `t` (SIGTERM) or `x` (SIGKILL). The signal is sent only if the pid still has the start time it
  had when asked, never to pid 1 or a group; a refusal is shown in the column's head.
- Ctrl `+`, `-` and `0` zoom (egui's zoom factor on top of the output's scale); it is remembered. The zoom grows
  everything alike; the columns are a fixed size in points, narrowed and then left out as the screen gets narrower.
- Bluetooth lists the connected devices only; with none it says "none connected". Paired devices are not shown.
- The clock is looked at once a second and redraws on the minute. The machine is read every 2 s, and only when a frame
  callback comes: the hub asks for one when a reading is due, so nothing is read while the compositor does not draw it
  (the screen is locked, or windows cover the hub: `render/frames.rs`); the card away is the exception
  (`background_stats`, `mini.md`). The graphs hold the last 60 readings and have
  no gap marks. The links and levels (`status.rs`) are asked for with each reading and arrive when they arrive (the volume and brightness keys also push their level at once through the daemon's `level` event); what
  the machine lacks, or what does not answer, is left out.
- The pointer highlights the row it moves over, scrolls a list with the wheel or a touchpad and shows the hand over a
  row. Where it rests when it arrives (the windows were hidden under it) does not take the highlight.
- An application whose icon is missing or draws nothing gets that of its kind (its `Categories`), else
  `application-x-executable`, else its name's first letter.
- Icons are loaded when a row is first drawn and cached as textures per icon name, rendered for the largest size they
  have been drawn at.

## Not done / unverified

- Run in a nested compositor inside a headless sway at 1920x1080 (keys only: a pointer was tried in tests only). Not tried
  at 2560x1440 outside the tests.
- Fractional scaling is not handled (integer buffer scale only).
- No recents or favourites, no localized names.
- The layer surface gets its output from `wl_output`; a hot-plugged output gets a surface when it appears. With no output at all the hub keeps running and waits.

## Tools: opening, leaving, panels

- A tool opens as soon as what is typed in the actions can only mean it (`deskkit/ui/docs/menu.md`). In `hub.toml`,
  followed while the hub runs: `open_at_once = false` asks for Enter again, `open_letters = 3` waits for that many
  letters (default 1), `open_typos = false` forgives no slip.
- In a tool the first Esc leaves the search field, so that the motion keys move; the next closes it or leaves the tool. `q`
  (`deskkit::hub::QUIT`) leaves for the apps where Esc would leave: with nothing open in the tool, no search typed and
  no sort being picked; in a search field it types.
  Sound, Bluetooth and the pictures start with no search; the networks keep theirs only while none is joined.
- Shift with a motion goes first to the tool's panels (`Tool::panel`: the pictures' directories, the sound's outputs,
  inputs and profiles, the network lists), then to the hub's columns.
- `mus` (`tools/mus.rs`) is the player's own view (`mpdgrid::Player`, `player/egui` as a library) on the whole screen,
  or on the whole of the mini hub's card, one page at a time there. It reads the player's config
  (`~/.config/mpdgrid/config.toml`), connects while it is shown and registers no media controls. It has the player's
  keys, and the hub sees only the Esc that leaves it.
- The mini hub's header says what the tool's subject is (`Tool::header`): processors over `top`, the sliders of the two
  devices in use over `aud`. `blu`, `clp`, `wrk` and `pic` have none (`Header::Bare`): their list takes the whole card.
