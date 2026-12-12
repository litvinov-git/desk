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
13. Moved into the desk monorepo (`litvinov-git/desk`, history kept); the old
    `litvinov-git/compositor` repo is no longer developed. Packaging recipes are
    `just compositor::pkg` and `just compositor::install`.

14. Grants and control (overnight, unreviewed, not committed): the grant table,
    `grant`/`delegate`/`revoke`/`can`/`windows`/window control/`spawn`/`key`,
    startup tools, and `cctl` (`ctl/`). Tested in a nested compositor
    (`ipc_grants.py`); not on the user's real session. The password prompt is
    not built, so there runtime grants are refused. Details: `docs/control.md`.

## Decisions from the start

- Workspaces are global; picking one shown on another monitor swaps them.
- A monitor always shows a workspace.
- Monocle handles fullscreen. Only dialogs and fixed size windows float.
- Resize and borders yes; gaps and animations no.
- X11 through `xwayland-satellite`.

## Installed on the user's machine

- Install is a local pacman package: `pkg/PKGBUILD` builds the checkout (no
  download; version `0.1.0.r<commits>.g<hash>`). `just install` builds it as the
  user and runs `sudo pacman -U`; do not prefix it with `sudo`, or `target/`
  becomes root-owned. A new build is used at the next login.
- The package installs `/usr/bin/compositor`, `/usr/bin/compositor-session`
  (the SDDM session's wrapper: sets `TERMINAL`, `WINDOW_MANAGER` and
  `DESKTOP_LOCK="pkill -USR1 -x compositor"`, logs to
  `~/.local/state/compositor.log`), `/usr/share/wayland-sessions/compositor.desktop`
  and `/usr/share/xdg-desktop-portal/compositor-portals.conf`. The wrapper and
  desktop file live in `resources/`.
- Until the user switches over, the older hand-placed copies are still in
  `/usr/local/bin/{compositor,compositor-session}` and
  `/usr/share/wayland-sessions/compositor.desktop`. They must be removed once
  (pacman will not overwrite them, and `/usr/local/bin` shadows `/usr/bin`).
  Check whether that happened (`pacman -Qo /usr/bin/compositor`) before
  assuming the package is what runs. A login through the packaged wrapper has
  not been tested.
- The screen sharing portal file is also in `~/.config/xdg-desktop-portal/`
  (command in `README.md`); the packaged system copy makes that redundant.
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
  security design in `docs/ipc.md`. Open: the password prompt, the grant
  indicator and revoke key, a real `screenshot` command, pointer input
  (`docs/control.md`), the launcher (startup grants for it exist, with an empty
  `Config::tools`). Install `cctl` in the package once wanted (not yet in
  `pkg/PKGBUILD`). Screenshots (grim/slurp or a built in tool) and
  the keys for them are undecided; the control design gives the compositor
  `screenshot` behind the `capture` scope.
- `Super+Ctrl+Escape` locks (the `Lock` action); the lock screen is `desk-lock` (`lock/`), no longer built in.
- Possible: lock before suspend.
- Missing features are listed under "Not implemented" in `README.md`.
