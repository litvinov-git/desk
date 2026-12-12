# compositor

A minimal Smithay compositor in the spirit of dwl. All configuration is
compile-time: edit the values in `compositor/src/config.rs` and rebuild. The types are in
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

## Lock screen

The compositor has its own lock screen: the time, a password field, the
keyboard layout, a Caps Lock warning and the battery level. It locks when the
lid closes, from a bind with the `Lock` action, and on `SIGUSR1`, for scripts and menus:

    pkill -USR1 -x compositor

The password is checked with PAM's `system-auth` rules, so nothing needs to be
installed. Escape clears the field. Colors are in `Config::lock_screen`.

Lock clients such as `waylock` still work. If one dies and leaves the screen
locked, `SIGUSR1` from another TTY brings up the built in lock to get back in.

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
  An application's fullscreen request switches to monocle until it is undone.
  Panels stay visible.
- Windows with a parent or a fixed size float, centered. Nothing else does.
- Focus follows the mouse: moving over a window focuses it. Moving focus with
  the keyboard brings the cursor along.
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
| Super (tap), Super+Space  | toggle the hub (hide the windows of the monitor, focus the hub; again: bring them back; fuzzel if there is no hub) |
| Super+Return, Super+R     | terminal                              |
| Super+Q                   | close window                          |
| Super+B                   | toggle dwindle/monocle                |
| Super+O                   | turn the split side by side / stacked |
| Super+J I K L             | focus left, up, down, right           |
| Super+Ctrl+J I K L        | swap left, up, down, right            |
| Super+arrows              | move the split divider                |
| Super+right drag          | move the split dividers with the mouse |
| Super+workspace key       | show workspace                        |
| Super+Ctrl+workspace key  | move window there and follow          |
| Super+G                   | system menu                           |
| Super+Escape              | dismiss notifications                 |
| Super+Ctrl+Q              | color picker                          |
| Super+Ctrl+Left, Right    | rotate monitor                        |
| Super+Ctrl+M              | laptop panel off/on                   |
| volume, brightness, media | also on the lock screen               |
| Ctrl+Alt+Fn               | switch VT                             |
| Ctrl+Alt+Backspace        | quit                                  |

## Layout of the source

`protocol/` is the messages tools and the compositor
exchange (see `docs/ipc.md`); the binary itself is the `compositor/` crate:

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
| `lockscreen/` | the built in lock: typing, PAM and its look             |
| `ipc/`        | the socket for tools and scripts (`docs/ipc.md`)        |

## Protocols

xdg-shell, xdg-decoration, xdg-activation, xdg-foreign, layer-shell,
session-lock, linux-dmabuf, linux-drm-syncobj, viewporter, single-pixel-buffer,
cursor-shape, xdg-output, clipboard and primary selection (also wlr and ext
data control), drag-and-drop, relative pointer, pointer constraints and
gestures, keyboard-shortcuts-inhibit, ext-image-copy-capture.

## Not implemented

Monitor scaling and output management; a screenshot key submap; touch and
tablets; input methods and virtual keyboards; idle notification and inhibit;
presentation-time; fractional scale; gamma control. Screen capture is of whole
outputs only; single windows cannot be shared.

## Credits

Parts of the pointer constraint, buffer synchronization and popup grab handling
follow Smithay's example compositor, anvil (MIT). niri (GPL-3.0) was used as a
reference for behaviour only.
