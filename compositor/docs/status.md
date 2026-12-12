# Status, as of 2026-12-12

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

14. Grants and control (written unattended, merged 2026-12-12, never run on the user's session): the grant table,
    `grant`/`delegate`/`revoke`/`can`/`windows`/window control/`spawn`/`key`,
    startup tools, and `cctl` (`ctl/`). Tested in a nested compositor
    (`ipc_grants.py`); not on the user's real session. The password prompt is
    not built, so there runtime grants are refused. Details: `docs/control.md`.
15. The lock screen became its own program, `desk-lock` (`lock/`); the compositor
    keeps ext-session-lock and starts it (`lock_command`). Bind `Super+Ctrl+Escape`.
16. The screenshot tool `desk-screenshot` (`screenshot/`), binds `Print`,
    `Shift+Print`, `Ctrl+Print`; `cctl screenshot` runs it. `Print` opens a
    keyboard driven overlay (screen, window, region); its window choice uses the
    `window-areas` IPC command.
17. The hub (`hub/`, first draft): a background layer-shell surface per output,
    started by `hub-session` from `Config::autostart`; a Super tap or Super+Space
    hides the windows of the monitor and focuses it (`wm/hub.rs`).
    Items 14 to 17 were tested only in a nested compositor, then merged and
    packaged (`cctl` is in the compositor package); the first real login with
    them is still to come.

18. Pointer control under the `input` scope (`cctl pointer`, `click`, `scroll`, `drag`), and no frame callbacks to a
    hub under windows. Tested in a nested compositor only.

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
- The package installs `/usr/bin/compositor`, `/usr/bin/cctl`, `/usr/bin/compositor-session`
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

## Password prompt (2026-12-12, after the list above)

`desk-prompt` (`prompt/`) and `authkit/` are built; runtime grants now ask for the password (`docs/control.md`,
decision 7). Tested nested: `tests/ipc_prompt.py` with a stand-in helper, and the real helper with a stand-in PAM rule.

## Not verified

- On the real session, that opening a window no longer flashes the hub (nested: only that windows still tile).
- On a TTY (the user may have since; ask): VT switching, touchpad, keyboard
  LEDs, monitor hotplug and turning the panel off, rotation direction, lid
  switch, media keys, color picker, device name matching, mouse drag resize.
- The grant prompt on the real session with the real password (needs the compositor package installed and a new login).
- Unlocking with the real password had not been reported back (now with `desk-lock`, which must be installed or the screen cannot be locked).
- The lock screen with several monitors, and with fractional scale.
- Pointer control: stopping a drag on physical input, a lock or a prompt; several monitors; the real session.
- The hub, the screenshot tool (its overlay above all) and the new binds on the real session; the hub's keyboard focus on an empty workspace, multi-monitor and hotplug.
- Screen sharing from a real browser or call; battery cost of 30 fps repeats.

## Open items

- The direction, agreed with the user: a desktop of separate binaries (launcher,
  audio, Bluetooth, network, file picker, lock client) over IPC. Build order and
  security design in `docs/ipc.md`. Open: the grant
  indicator and revoke key, a real `screenshot` command in the compositor
  (`cctl screenshot` only checks the `capture` scope, then runs `desk-screenshot`), growing the hub from its first draft (settings
  are flags and environment variables; startup grants exist, with an empty
  `Config::tools`), true toplevel capture for window screenshots.
- **Open question: who restarts the hub.** Today the compositor autostarts `hub-session`
  (`hub/resources/hub-session`, a shell loop that reruns `hub` after a second; it ends on exit 0 or 3).
  Nothing watches the wrapper itself, so if it is killed the hub stays down until the next login. The
  package no longer ships an XDG autostart entry, so no other session starts a hub. Options:
  (a) the compositor supervises the hub itself (spawn `hub` directly, respawn on exit with a delay and a
  cap on crash loops), which keeps the desktop independent of systemd and drops `hub-session`;
  (b) a systemd user unit with `Restart=on-failure` (journald logs, start limits), which needs
  `WAYLAND_DISPLAY` imported into the user manager and only works on systemd machines.
  Leaning to (a); not decided or built. It would also apply to other tools started with the session.
- `Super+Ctrl+Escape` locks (the `Lock` action); the lock screen is `desk-lock` (`lock/`), no longer built in.
- A short gap can still show what is behind the windows when one is closed: the others grow before they have redrawn.
  Opening one is fixed (`configure_new`, `docs/architecture.md`). A fix would keep the old frame until the clients
  have committed their new size, with a timeout. Not done; ask the user whether it bothers them.
- Possible: lock before suspend.
- Missing features are listed under "Not implemented" in `README.md`.
