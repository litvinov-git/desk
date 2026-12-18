# notif: the desktop's notification daemon

`desk-notify` serves org.freedesktop.Notifications 1.2 on the session bus, keeps the queue, the timers and the history,
and is controlled with `notifctl` over a socket of its own. It follows mako (`man 5 mako`, `man 1 makoctl`) for
behaviour and for the shape of the config and the control (`docs/design.md` says where it does not). Three crates:
`core/` (package `notif-core`), `notif/` (package and binary `desk-notify`, a library too) and `ctl/` (package and
binary `notifctl`). Paths in this file are relative to this directory; shell commands run from the repository root.

The popups (a layer-shell surface, `notif/src/ui.rs`) are a `Presenter` of the daemon, read `docs/popup.md` before
touching them. The hub's notification center is not here: it plugs into the control socket, `docs/protocol.md`.

## Layout

| File | Role |
|---|---|
| `core/src/model.rs` | `Notice` (what `Notify` sends), `Notification`, `Hints`, urgency, close reasons, `Image` (raw hint decoded to RGBA, bounded) |
| `core/src/center.rs` | `Center`: the queue, replacement, timers as pure state, history, modes, grouping; its effects are signals, events and the shown list |
| `core/src/config.rs` | `notif.toml`: globals, settings, rules with criteria, modes; `Config::resolve` |
| `core/src/markup.rs` | the body markup subset (`b i u a`, entities) |
| `core/src/wire.rs`, `client.rs` | the control socket's messages and the blocking client (for `notifctl` and the center) |
| `notif/src/daemon.rs` | the one thread that owns the `Center`: sleeps until a message or the next expiry |
| `notif/src/dbus.rs` | the D-Bus interface, the hints parsed, the signals sent |
| `notif/src/control.rs` | the socket (`$XDG_RUNTIME_DIR/desk-notify-$WAYLAND_DISPLAY.sock`, 0600), a thread per connection |
| `notif/src/popup.rs` | `Presenter` and `Feedback`: the seam to the popups |
| `notif/src/ui.rs` | the popups: a thread with the Wayland connection, the layer surface while something is shown, deskkit's `notification::stack` on the CPU, pointer clicks |
| `notif/src/view.rs` | the popups' pure parts: the daemon's notifications as deskkit's, pictures, hit testing, the input region, when the picture next changes |
| `tests/nested.sh`, `steps.sh`, `check.sh` | the popups end to end in a nested compositor (`just notif::nested OUT`) |
| `notif/tests/integration.rs` | the daemon on a private bus |
| `ctl/src/main.rs` | `notifctl` |

`core` never reads a clock, opens a socket or knows D-Bus: whoever drives it passes `Now` and reads `Effect`s. Keep it
that way; it is what makes the queue testable to the millisecond.

## Checks

    just notif::check     # fmt, clippy, tests (the daemon's against a private bus), rustdoc
    just notif::nested /abs/out   # the popups in a nested compositor on a private bus: PNGs and run.log to read
    just notif::pkg       # builds pkg/PKGBUILD as you; just notif::install adds the sudo pacman call (the user's, never yours)

## Care

- **Never claim `org.freedesktop.Notifications` on the user's session bus**: the session may run its own daemon, and
  the notifications are the user's. Tests and manual runs use a private bus: `dbus-daemon --nofork --config-file=…`
  with a config of its own (see the `Rig` in `notif/tests/integration.rs`), its own `XDG_RUNTIME_DIR` and
  `XDG_CONFIG_HOME`, and your own processes, stopped by pid.
- The daemon never replaces an owner of the name (zbus asks to by default: `dbus.rs` turns that off) and says so.
- Idle means idle (the popups too: no surface, no timers, no frame loop while nothing is shown; the surface and its
  memory exist only while something is): no timers but the next expiry, no polling, no frame loops. `it_sleeps_when_idle` measures it.
- The images of the hints are decoded with a size bound (`model.rs`); keep every limit when touching the parsing.
- The D-Bus method handlers must not block the executor: they only pass a message and await the answer.
