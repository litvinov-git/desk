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

## Corners, gaps and the wallpaper

`render/corners.rs`: a window's content is drawn with a texture shader that cuts it to a rounded rectangle found in
the framebuffer (`gl_FragCoord`, through the frame's projection, so every output transform works), and its border is a
pixel shader ring. Such elements have no `underlying_storage`: on a DRM plane they would show unclipped. Their opaque
regions leave the corners out. Gaps are applied around the dwindle tree (`gap_area`, `gapped` in `wm/arrange.rs`);
`model/` knows nothing of them.

`render/paper.rs`: a thread has `compositor wallpaper` prepare the pictures (nothing is decoded in the compositor),
reads them and sends them over a calloop channel; the pixels are dropped once a texture is made of them.

## Type-ahead (`input/typeahead.rs`)

A bind with `Action::Open` starts a program that takes the keyboard, with an `XDG_ACTIVATION_TOKEN`. Key events are
queued untouched, before xkb sees them, so typing them later is the same as typing them then; the releases of keys that
were down already pass. They are typed once the client that activated a surface with the token has the keyboard, and
forgotten after `Config::typeahead_timeout`, on a lock or password prompt and when the session is switched away. Binds
(VT keys included) pressed meanwhile wait too. Keys injected over the IPC are not held.

## Things that have bitten

- A new toplevel is configured with its future tile on its first commit (`configure_new`) but enters the layout only
  with its first buffer. Placing it earlier shrinks the other windows while its tile is still empty, and what is
  behind them (the hub) flashes through.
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

The password prompt for a grant (`ipc/prompt.rs`) is the one request answered later: `ipc_command` returns `None` and
the reply is sent when the helper (`prompt/`) answers or the prompt is taken down. While `State::prompting()` it is
modal, much like the lock: `focus_target`, `hit` and `elements` show and reach only its surface (identified by the
helper's private Wayland connection), and binds other than media keys and locking are off. Anything that would hide it
or make it moot calls `cancel_prompt`.

## The hub

The hub (`hub/` in the repository) is an ordinary layer-shell client on `Layer::Background`; the compositor only
knows its namespace (`Config::hub`, in `config.rs`). `wm/hub.rs` holds the behaviour:

- With `Hub::under_windows` off (the default) the hub is neither drawn nor hit while its monitor shows a window
  (`State::leaves_out`), so gaps and translucent windows show the plain background. It stays mapped, but gets no frame callbacks then, so it stops
  drawing and reading the machine.
- `State::hub_monitor` is the monitor whose windows are hidden. `State::visible(monitor)` returns nothing for it, which
  is all that drawing, hit testing and directional focus need: the windows are neither drawn nor hit, only the layers.
- `Action::ToggleHub` (Super tapped alone, `Config::super_tap`) brings up one of the hub's two views, or puts away
  the one that is up. Over windows that is `Hub::view`, on an empty workspace `Hub::empty_view`; by default the card
  (`Hub::mini`: the compositor sends the hub the message itself, and runs `command` only if nothing took it; keys
  are held as for `Action::Open`) and the full hub. `Action::ToggleCard` (no key by default) is the card alone. The card is up while a `Layer::Top` surface of
  its namespace takes the keyboard. `Action::ToggleFullHub` (no key by default) is always the full hub: it shows it on the
  focused monitor and focuses its surface, or restores the windows. Without a hub surface there it does nothing.
- With `empty_view` set to `Mini`, the full hub is not drawn on an empty workspace either, nor given its keyboard,
  until it is asked for.
- A character key with only Super held and no bind of its own is a tap and then the key (`State::type_in_hub` in
  `input/keyboard.rs`): Super is released through the ordinary key path, which keeps the xkb layout (Smithay's
  `set_modifier_state` would reset it), the hub is shown, and the key is forwarded to it. Only for the first key after
  Super, and not while shortcuts are inhibited, locked, prompting or an exclusive layer is up. Where the view is the
  card, it is asked for and the key is held for it (`input/typeahead.rs`).
- The windows come back when a window maps on that monitor (an app launched from the hub), when a window is focused,
  or when a workspace is shown (Super+letter). Unplugging the monitor forgets the state.
- `focus_target` gives the keyboard to the hub's surface while it is shown, and also on a workspace with no windows,
  so the launcher is usable on an empty workspace. An exclusive layer (a lock-like panel) still wins.
- The hub is started with the session by the compositor itself (`Config::tools`, `ipc/tools.rs`): with a startup
  grant of `inspect` and `windows` for its window list, and again when it dies (not after exit 0; given up after five
  runs in a row shorter than ten seconds). Without `/usr/bin/hub` there is no hub; where grants are off it runs without one.

## Lock screen

The lock screen is the separate program `desk-lock` (`lock/`, see `lock/docs/design.md`). The compositor's part is
`handlers/lock.rs`: ext-session-lock-v1 on the server side, and the starting of the client.

- `State::lock_screen` (the `Lock` action, the lid, `SIGUSR1`, IPC `lock`) starts `config.lock_command` with the
  compositor's environment. It does nothing while a living client holds the lock or one is starting.
- Locked means a client's lock object exists, even if the client has died. Locked, only the lock surfaces are drawn;
  with no surface for a monitor it stays blank, never showing the session. Confirmation waits until every monitor has
  been drawn without the session.
- Safe failure: a dead client leaves the session locked, and a 2 s watchdog (`start_lock_watchdog`) starts the client
  again; the new one takes the dead lock over. A living client cannot be taken over. If the client cannot be started
  when the lock is asked for, nothing is locked (logged). A hung client is killed from a text console
  (`pkill -x desk-lock`); VT switching works while locked.
- While locked, `input/keyboard.rs` forwards keys to the lock surface; only binds marked `locked` (media keys) and VT
  switching are acted on.
- The IPC `lock` command only locks; no command unlocks (`docs/ipc.md`).
