# Architecture

A crate in the desk workspace: `compositor/` is the binary, `protocol/` the messages it will
exchange with tools (`docs/ipc.md`). In the compositor: one calloop event loop,
one `State` (`state.rs`). Smithay is pinned
to git revision `385347e` in `compositor/Cargo.toml`; its source is under
`~/.cargo/git/checkouts/smithay-*/`. Rendering is a single `GlesRenderer` on
the primary GPU. The directory table is in `README.md`.

## Flow

Events (Wayland, libinput, udev, timers, channels, signals) change `State`.
After each batch `main.rs` calls `State::refresh` (configuration hooks, popups,
keyboard and pointer focus), then draws if `needs_redraw` was set.

- `model/` is pure (dwindle tree, workspaces on monitors) and unit tested.
- `wm/` turns the model into geometry, focus and processes.
- `render/mod.rs` `State::elements` is the single description of what a monitor
  shows. The backends and screen capture all use it.

## Things that have bitten

- The layer map is behind a non-reentrant `std::sync::Mutex`. Collect windows
  (`visible()`) *before* calling `layer_map_for_output`, or it deadlocks.
- Smithay's `set_modifier_state` drops the active layout. `input/devices.rs`
  restores modifiers first, then the layout.
- A popup menu from a panel that never takes the keyboard must not be given a
  keyboard grab, or it is dismissed at once (`menu_takes_keyboard`).
- The log line "surface missing from known popups" on closing a menu is a
  harmless Smithay quirk.
- `SIGUSR1` is blocked and read from the event loop. It must be set up before
  any thread starts, and every child process needs its signal mask cleared
  (`wm/spawn.rs`).

## Screen capture (`render/capture.rs`)

ext-image-copy-capture, shared memory only. Each session keeps a damage tracker
and its last pixels. A changed monitor is rendered and sent at once; an
unchanged one is answered from the copy after 33 ms. Do not hold requests until
something changes: `xdg-desktop-portal-wlr` then gets disconnected ("create_frame
sent before the previous frame was destroyed") when a viewer pauses and resumes
the stream.

## IPC

`ipc/` is a socket on the compositor (`docs/ipc.md` has the design and the
security reasoning). Clients are calloop sources, edge triggered, and every wake
up reads until it would block (at most 256 KiB, then the rest is scheduled).
`Ipc` and `Client` live in `State`; a client's stream is held twice: the event
loop owns one end for readiness, the client entry a `try_clone` for reading and
writing. A client leaves the books through `ipc_forget`, which gives back the
event loop's token: from inside its own callback return `PostAction::Remove`,
from anywhere else `loop_handle.remove(token)` (`ipc_drop`). Subscribers are told
of changes in `State::refresh` and when events are dispatched.

## The hub

The hub (`hub/` in the repository) is an ordinary layer-shell client on `Layer::Background`; the compositor only
knows its namespace (`Config::hub`, in `config.rs`). `wm/hub.rs` holds the behaviour:

- `State::hub_monitor` is the monitor whose windows are hidden. `State::visible(monitor)` returns nothing for it, which
  is all that drawing, hit testing and directional focus need: the windows are neither drawn nor hit, only the layers.
- `Action::ToggleHub` (Super tapped alone, `Config::super_tap`; also Super+Space) shows the hub on the focused monitor
  and focuses its surface, or restores the windows. Without a hub surface there it runs `Hub::fallback` (the old
  fuzzel menu) instead.
- The windows come back when a window maps on that monitor (an app launched from the hub), when a window is focused,
  or when a workspace is shown (Super+letter). Unplugging the monitor forgets the state.
- `focus_target` gives the keyboard to the hub's surface while it is shown, and also on a workspace with no windows,
  so the launcher is usable on an empty workspace. An exclusive layer (a lock-like panel) still wins.
- The hub is started with the session by `Config::autostart` (`hub-session`, which restarts it).

## Lock screen

| File | Role | Knows the compositor? |
|---|---|---|
| `lockscreen/prompt.rs` | typed password, checking, error; unit tested | no |
| `lockscreen/auth.rs` | PAM `system-auth`, own FFI | no |
| `lockscreen/battery.rs` | `/sys/class/power_supply` | no |
| `lockscreen/ui.rs` | egui drawing and clock text | only `LockStyle` |
| `lockscreen/mod.rs` | lock/unlock, PAM thread, one second timer | yes |
| `render/lock.rs` | egui_glow into a texture per monitor | yes |

- Locked means a live or dead lock client, or the built in lock
  (`handlers/lock.rs`). Both are drawn instead of the session; if drawing the
  built in one fails the monitor stays blank, never showing the session.
- egui is told each monitor's scale per pass (`pass_input` in `render/lock.rs`).
  Never change its zoom factor between monitors: egui answers by resizing the
  previous pass's screen, which clips the next monitor's background (tested).
- While it is up, `input/keyboard.rs` intercepts every key. Binds marked
  `locked` and VT switching still work.
- A living lock client cannot be taken over, and clients are refused while the
  built in lock is up. A dead client's lock can be taken over by the built in
  one, as a way back in.
- fastframe supplies the system fonts and text rendering, looked up on a thread
  because it asks the desktop portal. `fastframe-ui`'s password input was left
  out: it keeps the text in egui's state where it cannot be wiped.
- A move into a separate binary would reuse `prompt`, `auth`, `battery` and
  `ui`. The session-lock client, surfaces and keyboard handling would be new.
