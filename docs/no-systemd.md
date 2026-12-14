# Plan: no dependency on systemd

Later, the desktop should run on a system without systemd. This is where it is used or assumed now (searched
2026-12-14). Nothing here has been tried on such a system.

## In the code

| Where | What it uses | Without systemd |
|---|---|---|
| `hub/hub/src/menu.rs`, `perform`: `reboot`, `shut` | `systemctl reboot` / `poweroff`, else `loginctl` | the fallback is for elogind; without it, a command the config names |
| `hub/hub/src/menu.rs`, `perform`: `logout` | `loginctl terminate-session "$XDG_SESSION_ID"` | works with elogind; else ask the compositor to quit |
| `hub/hub/src/status.rs`, `set_brightness` | logind's `SetBrightness` on `session/auto`, over D-Bus | elogind has the interface (check `session/auto`); else write `/sys/class/backlight` with a udev rule for the permission |
| `compositor/compositor/src/main.rs`, start up | `dbus-update-activation-environment --systemd` | drop `--systemd` where there is none (check what it does there) |

## Assumed of the session

- **`XDG_RUNTIME_DIR`** is set by `pam_systemd`. The compositor's IPC socket is off without it, `cctl` and the mini
  hub's socket need it; only the hub's instance lock falls back to the temporary directory. Elogind or `turnstile`
  also provide it.
- **`XDG_SESSION_ID`**, from the same place, used by `logout`.
- **The seat.** The compositor opens the GPU and input devices through `libseat`, which here goes through logind
  (`seatd.service` is disabled). Without logind: run `seatd` under another init and add the user to its group, or
  use elogind.
- **The D-Bus session bus**, started by the systemd user manager. The session would have to start one
  (`compositor/resources/compositor-session`, e.g. through `dbus-run-session`).
- **Services the user manager starts.** `Config::autostart` is empty: PipeWire, WirePlumber, `pipewire-pulse`, MPD,
  the notification daemon (mako) and the portals are running because of user units or D-Bus activation. They would
  need starting by the autostart or a user service manager. The volume keys and the hub's sliders need PipeWire or
  PulseAudio; the player needs MPD.
- **Permissions** for NetworkManager and Bluetooth: neither needs systemd itself, but polkit's "active session" rules
  need logind or elogind.

## Libraries and packaging

- `libudev`, which `smithay` and `libinput` use for devices, comes from `systemd-libs` here. `eudev` or
  `libudev-zero` would replace it.
- `compositor/pkg/PKGBUILD` depends on `systemd-libs` by name. The packages are Arch's, so another distribution or
  Artix needs its own.

## Development only

Every `justfile` builds through `systemd-run --user --scope` to limit the CPU (the convention in `CLAUDE.md`). Without
systemd, `just` fails outright: keep `nice`, and use `systemd-run` only where it exists.

## Order

1. The justfiles, and `--systemd` in the compositor: small, and they change nothing here.
2. Power, logout and brightness behind commands the config can name, with today's as the defaults.
3. The session script: the D-Bus bus, and the services the session needs.
4. Try it on a system without systemd (a virtual machine with Artix or Void), and write down what else broke.
