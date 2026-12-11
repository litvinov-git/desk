# Status, as of 2026-12-11

## History

On `main`:

1. Initial compositor from the brief in `CLAUDE.md`.
2. Config separated from core; edge cases checked against anvil and niri.
3. Behaviour and keys brought closer to the user's Hyprland setup; event hooks
   and monitor controls in `api.rs`; lid lock.
4. Super+O split toggle; per-device settings (Caps/Escape swap on the built-in
   keyboard only).
5. Screen sharing: portal configuration and the capture pacing.

The lock screen:

6. Built in lock screen.
7. Its typing logic split into `lockscreen/prompt.rs`.
8. Battery, larger layout: layout name and battery face each other under the
   field, Caps Lock between them, a bolt across the battery when plugged in.
9. Lock screen background clipped on a larger monitor: fixed (egui scale per
   pass). The user had not confirmed it on their screen at the time.
10. `lock` merged into `main`; `origin` is `git@github.com:litvinov-git/compositor.git`.
11. Cargo workspace (`compositor/`, `protocol/`); the wire format for IPC.
12. The `ipc/` module: the socket and its safe tier of commands and events.
    Tested live in a nested compositor (`compositor/tests/ipc_live.py`), not on
    the user's session yet.

## Decisions from the start

- Workspaces are global; picking one shown on another monitor swaps them.
- A monitor always shows a workspace.
- Monocle handles fullscreen. Only dialogs and fixed size windows float.
- Resize and borders yes; gaps and animations no.
- X11 through `xwayland-satellite`.

## Installed on the user's machine

- `/usr/local/bin/compositor` is a copy (not a symlink) of a release
  build; check its date against `git log` before assuming it is current. Rebuilding does not change the session until:
  `sudo install -m755 target/release/compositor /usr/local/bin/compositor`
- `/usr/local/bin/compositor-session` is the SDDM session's wrapper
  (`/usr/share/wayland-sessions/compositor.desktop`). It sets `TERMINAL`,
  `WINDOW_MANAGER` and `DESKTOP_LOCK="pkill -USR1 -x compositor"`, and logs to
  `~/.local/state/compositor.log`.
- The screen sharing portal file is installed in
  `~/.config/xdg-desktop-portal/` (command in `README.md`).
- The user's daily compositor so far is Hyprland (`~/.config/hypr/`, read it,
  don't change it).

## Not verified

- On a TTY (the user may have since; ask): VT switching, touchpad, keyboard
  LEDs, monitor hotplug and turning the panel off, rotation direction, lid
  switch, media keys, color picker, device name matching, mouse drag resize.
- Unlocking with the real password had not been reported back.
- The lock screen with several monitors.
- Screen sharing from a real browser or call; battery cost of 30 fps repeats.

## Open items

- The direction, agreed with the user: a desktop of separate binaries (launcher,
  audio, Bluetooth, network, file picker, lock client) over IPC. Build order and
  security design in `docs/ipc.md`. Open: `compositorctl`, tool spawning with an
  inherited descriptor, the launcher. Screenshots (grim/slurp or a built in tool) and
  the keys for them are undecided.
- No keybind locks the screen (the `Lock` action exists); offered, not asked.
- Possible: lock before suspend.
- Missing features are listed under "Not implemented" in `README.md`.
