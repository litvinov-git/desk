# compositor

A minimal Smithay compositor in the spirit of dwl. The configuration is
compile-time (but for the look, the basic keys and the wallpaper, see Looks): edit the values in `compositor/src/config.rs` and rebuild. The types are in
`compositor/src/settings.rs`, and only `main.rs` reads the configuration, handing it to the
core.

## Running

    cargo build --release
    target/release/compositor            # from a TTY
    target/release/compositor --winit    # nested in another compositor
    target/release/compositor -c rio     # run a command at startup

Without a flag it runs nested if `WAYLAND_DISPLAY` or `DISPLAY` is set, and on
the hardware otherwise.

X11 applications need `xwayland-satellite`.

## Looks

Three values in `config.rs`; 8 px gaps and corners as shipped:

- `gap`: pixels between tiles, and between them and the screen's edges.
- `corner_radius`: how round windows' corners are, the border's included. Popups are not rounded.
- `smart_gaps` (on): a tiled window that is the only one on its workspace gets no gap, no border and square corners.
  `smart_gaps_monocle` (on): the same for the window monocle shows. With either off, the gaps and the border are
  drawn there. Floating windows over it do not count.

The wallpaper is the one thing read while running, from `~/.config/desk/theme.toml`, which sets it for the whole
desktop (top-level keys, before any `[section]`); `~/.config/desk/compositor.toml` overrides it key by key, as
`lock.toml` and `hub.toml` do for theirs (`wallpaper/` in the desk repository). Without one the background is
`Config::background`.

    wallpaper = "~/Pictures/picture.jpg"   # jpeg or png
    blur = 24                              # radius on a monitor 1080 high; 0 keeps it sharp
    dim = 50                               # percent darker

It is looked at again when the monitors or the workspaces they show change; `compositor wallpaper` prepares it at
once. It shows in gaps, round corners and translucent windows, and on an empty workspace without the hub.

The same `compositor.toml` has the look and some keys, read at startup, again when the file changes and on `SIGHUP`
(`kill -HUP $(pidof compositor)`); a mistake in it is logged and changes nothing. Hooks, workspaces, devices and
everything about grants (the tools, the prompt) stay in `config.rs`. The keys and actions are documented at the top of
`compositor/src/user.rs`.

    gap = 8
    corner_radius = 8
    [border]
    focused = "#eecd88"
    [binds]
    "super+t" = "spawn foot"       # replaces the key of `config.rs`; "none" frees it

## Extending from the configuration

`api.rs` is the whole interface. `Config::on_event` is called after a monitor is
added or removed (also when enabled or disabled) and when the lid or tablet
switch flips. A key can run any function with `Custom(function)`. Both get a
`&mut dyn Api`: spawn commands, run actions, list monitors, turn them off and on,
lock the screen, rotate them. `config.rs` uses this to lock when the lid closes and to turn the
laptop panel off while an external monitor is connected:

    if let Event::Switch { switch: Switch::Lid, on: true } = event {
        api.lock();
    }

## Access for tools

Tools talk to the compositor over a socket (`docs/ipc.md`), with `cctl` as the client. Queries and layout commands are
open to every process of the user. Seeing windows, keys and the pointer, window control, starting programs and `cctl screenshot` need a
grant, which you allow by typing your password:

    cctl allow control: claude     # runs the command with the grant
    cctl grants                    # what is live
    cctl revoke                    # end your own

The prompt is `desk-prompt`, which the compositor runs from `/usr/bin` only (`prompt_command`). `docs/control.md` has
the design and its limits.

## Lock screen

The lock screen is a separate program, `desk-lock` (`lock/` in the desk repository), a client of ext-session-lock-v1.
The compositor only implements the protocol and starts the client (`lock_command` in `config.rs`, found in `PATH`):
when the lid closes, from the `Lock` action (`Super+Ctrl+Escape`), on `SIGUSR1` for scripts and menus
(`kill -USR1 $(pidof compositor)`), and for `lock` over the IPC socket. The client checks the password with PAM and
asks for the session back; nothing else can unlock it. If the client dies while the screen is locked, the session stays
locked and the compositor starts it again. If it cannot be started at all, nothing is locked. See `lock/docs/design.md`.

Other lock clients such as `waylock` also work (start them yourself).

## Input devices

`Config::devices` overrides the keymap or pointer speed of single devices, by
their libinput names. The compositor logs each device name as it appears (so
does `libinput list-devices`). The keymap follows the keyboard being typed on; the selected layout is
shared.

## Screen sharing

Apps share the screen through `xdg-desktop-portal`, with
`xdg-desktop-portal-wlr` capturing. The portal service needs to be told to use
it for this desktop:

    install -Dm644 resources/compositor-portals.conf \
        ~/.config/xdg-desktop-portal/compositor-portals.conf

Changes are sent as they happen. A still screen is repeated at 30 fps from a
copy, without drawing it again.

## Behavior

- Workspaces A S D Z F C V X are fixed. Every monitor shows exactly one.
  Selecting a workspace visible on another monitor swaps the two.
- Layouts, per workspace: dwindle (splits are preserved) and monocle.
  An application's fullscreen request switches to monocle until it is undone; it is then monocle in every way, with
  the look `smart_gaps_monocle` gives.
  Panels stay visible.
- Windows with a parent or a fixed size float, centered. Nothing else does.
- Focus follows the mouse: moving over a window focuses it. Moving focus with
  the keyboard brings the cursor along.
- A new window takes its place once it has drawn something; until then the others keep their tiles.
- Closing a window focuses the one that takes its place.
- The cursor hides while typing and after 10 seconds without use.
- A client may take over the shortcuts (VMs, remote desktops); VT switching
  still works.
- A workspace with an app starts it when selected (not when a window is moved
  there) and the app has no window.
  The app's windows open on that workspace, which is then shown.

## Keys

| Key                       | Action                                |
|---------------------------|---------------------------------------|
| Super (tap)               | the hub: its mini card over windows, the full hub on an empty workspace; again: put it away                      |
| Super + an unbound key    | bring up the hub and type the key there (the focused window sees only Super) |
| Super+Return, Super+R     | terminal (`desk-term`)                |
| Super+Q                   | close window; with the hub in front, put the hub away instead |
| Super+U                   | toggle dwindle/monocle                |
| Super+O                   | turn the split side by side / stacked |
| Super+J I K L             | focus left, up, down, right           |
| Super+Ctrl+J I K L        | swap left, up, down, right            |
| Super+arrows              | move the split divider                |
| Super+right drag          | move the split dividers with the mouse |
| Super+workspace key       | show workspace                        |
| Super+Ctrl+workspace key  | move window there and follow          |
| Super+Escape              | dismiss notifications                 |
| Super+Ctrl+Escape         | lock the screen (`desk-lock`)         |
| Print | screenshot overlay: choose screen, window or region (`desk-screenshot`); keys typed before it is up go to it |
| Shift+Print, Ctrl+Print | screenshot of the screen, of the focused window |
| Super+Ctrl+Q              | color picker                          |
| Super+Ctrl+Left, Right    | rotate monitor                        |
| Super+Ctrl+M              | laptop panel off/on                   |
| volume, brightness, media | also on the lock screen               |
| Ctrl+Alt+Fn               | switch VT                             |
| Ctrl+Alt+Backspace        | quit                                  |

## Layout of the source

`protocol/` is the messages tools and the compositor
exchange (see `docs/ipc.md`), `ctl/` the client `cctl`, `prompt/` the password prompt `desk-prompt`; the binary itself
is the `compositor/` crate:

| Path (in `src/`)        | Contents                                    |
|---------------|-----------------------------------------------------------|
| `config.rs`   | workspaces, apps, keys, colors, input settings            |
| `settings.rs` | the types of the configuration, and the actions           |
| `api.rs`      | what configuration code may call, and the events it gets  |
| `model/`      | dwindle tree, workspaces and monitors (pure, unit tested) |
| `state.rs`    | the compositor state and its construction                 |
| `wm/`         | monitors, windows, geometry, focus, actions, processes    |
| `input/`      | keyboard, pointer, gestures, hit testing                  |
| `render/`     | drawing, cursor, screenshots, frame callbacks             |
| `handlers/`   | Wayland protocols                                         |
| `backend/`    | TTY (`udev.rs`) and nested (`winit.rs`)                   |
| `ipc/`        | the socket for tools and scripts (`docs/ipc.md`)        |

## Protocols

xdg-shell, xdg-decoration, xdg-activation, xdg-foreign, layer-shell,
session-lock, linux-dmabuf, linux-drm-syncobj, viewporter, single-pixel-buffer,
cursor-shape, xdg-output, clipboard and primary selection (also wlr and ext
data control), drag-and-drop, relative pointer, pointer constraints and
gestures, keyboard-shortcuts-inhibit, ext-image-copy-capture.

## Not implemented

Monitor scaling and output management; touch and
tablets; input methods and virtual keyboards; idle notification and inhibit;
presentation-time; fractional scale; gamma control. Screen capture is of whole
outputs only; single windows cannot be shared.

## Credits

Parts of the pointer constraint, buffer synchronization and popup grab handling
follow Smithay's example compositor, anvil (MIT). niri (GPL-3.0) was used as a
reference for behaviour only.
