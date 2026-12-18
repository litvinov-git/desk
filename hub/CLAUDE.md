# hub

The desktop's hub: the time and the machine beside the applications (and the notification center, and the processes if the config asks), Space for the hub's own actions (top, net, aud, screen, lock, logout, reboot, shut), thin lines between them, living on a wlr-layer-shell `BACKGROUND` surface
that covers every output, below all regular windows. It shows through on an empty workspace, and when the compositor
hides the windows of a monitor (Super tapped alone). First draft: it works and is meant to be tuned.

## Working on this project

This is the `hub/` project of the desk monorepo (see the root `CLAUDE.md`). One crate, `hub/` (package `hub`, the
binary). Shell commands run from the repository root.

- `docs/overview.md`: how it fits together (the modules, the compositor's side, what could not be verified).
- `docs/mini.md`: the mini hub, the card over the windows (`hub mini [pane]`, a Super tap over windows): its surfaces, its state and what
  it shares with the hub.
- `docs/bluetooth.md`: the Bluetooth tool (`src/blu.rs`), its pairing agent and its test against a mock BlueZ.
- `docs/design.md`: what the look is after; read it before changing how anything looks.
- `docs/network.md`: the network tool's backend (`src/net.rs`): NetworkManager over D-Bus, where secrets go, and the
  stand-in NetworkManager it is tested against. Never try it on the user's network.
- `docs/notifications.md`: the notification center, a column of the hub, the seam (`src/notifs.rs`) over which it is given
  the notifications and asks what to do with them, and the source over `desk-notify`'s control socket (`src/notifs/daemon.rs`:
  threads, reconnecting, pictures, the times of the cards). Test it only against a private bus (`notif/CLAUDE.md`), never
  the session's.
- `docs/clipboard.md`: the clipboard's history (`src/clips.rs`): what is recorded and what never, its bounds, the
  `clipboard_save` key of `hub.toml`, and its test against a throwaway compositor.
- The look comes from `deskkit` (`deskkit/ui/src/hub.rs`: its own colours, columns, app row; `monitor.rs`: the machine; `tasks.rs`: the processes; `actions.rs`, `networks.rs`, `outputs.rs`: what takes the apps' place). New
  looks are drafted in `deskkit/mockup/` first (root `CLAUDE.md`, "Drafting UI"), then ported; do not tune numbers here.
- Both lists behave as the player's do, except that their searches are typed into from the start; their fields are not drawn until the first letter or `f` (a search field is shown only while in use, `deskkit/ui/docs/prompt.md`). The big hub and the mini hub draw the same lists (`Hub::middle`), the mini one under its header.
- Configuration: the wallpaper (`wallpaper`, `blur`, `dim`, all optional) from `~/.config/desk/theme.toml`, overridden key
  by key by `~/.config/desk/hub.toml` (`../wallpaper/`, prepared by `hub wallpaper`); in `hub.toml` also `notifications = false` to leave out the notification center's column (on by default, `docs/notifications.md`), `processes = true` for a processes' column beside the apps, off by default (followed while the hub runs), `clipboard_size` the clipboard history's bound in MiB (16; `docs/clipboard.md`), `touchpad_speed` how fast a touchpad scrolls, in per cent (180; 100 is Wayland's deltas as they come, GTK scrolls 250), `background_stats = false` not to read the card's figures while it is away
  (on by default, `docs/mini.md`), and the environment variable `HUB_ICON_THEME`. The compositor's side (the `hub` namespace, Super, the autostart) is in
  `compositor/compositor/src/config.rs`.

## Checks

    just hub::check        # fmt, clippy -D warnings, tests, rustdoc
    just hub::build

Packaging follows the root convention: `just hub::pkg` builds `pkg/PKGBUILD` as you; `just hub::install` (or the root
`just install`) installs it. Never install or run `sudo` for the user: give them the command.

## Care

- `menu.rs` holds what takes the apps' place. The pickers (`net.rs`, `audio.rs`) run nothing until `Hub::go_live`, and
  only `Start::launch` locks, logs out or powers off: tests do neither. Keep it so, and never try them on the user's machine.
- Test only in a nested compositor (`compositor/docs/testing.md`) with your own processes; the single-instance lock
  is per `WAYLAND_DISPLAY`, so a nested hub never meets the session's.
- The hub lists and can end the user's processes. Try that only in a process namespace of its own, on processes the test
  started (`compositor/docs/testing.md`, "The hub").
- The hub draws only when something changed (a key, the pointer, the minute, a reading every 2 s, an event of the notification daemon). Do not add a frame loop or a polling loop: a thread waits in the kernel (`read`, `poll`) and wakes the context.
- Swap interval is 0: the surface is below other windows and may never get a frame callback; a blocking swap
  would freeze the daemon.

## Open

See `TODO.md`.
