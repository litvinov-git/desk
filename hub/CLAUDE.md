# hub

The desktop's hub: the time and the machine beside the applications (and the processes, if the config asks), Space for the hub's own actions (top, net, aud, screen, lock, logout, reboot, shut), thin lines between them, living on a wlr-layer-shell `BACKGROUND` surface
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
- `docs/clipboard.md`: the clipboard's history (`src/clips.rs`): what is recorded and what never, its bounds, the
  `clipboard_save` key of `hub.toml`, and its test against a throwaway compositor.
- The look comes from `deskkit` (`deskkit/ui/src/hub.rs`: its own colours, columns, app row; `monitor.rs`: the machine; `tasks.rs`: the processes; `actions.rs`, `networks.rs`, `outputs.rs`: what takes the apps' place). New
  looks are drafted in `deskkit/mockup/` first (root `CLAUDE.md`, "Drafting UI"), then ported; do not tune numbers here.
- Both lists behave as the player's do, except that their searches are open from the start.
- Configuration: the wallpaper (`wallpaper`, `blur`, `dim`, all optional) from `~/.config/desk/theme.toml`, overridden key
  by key by `~/.config/desk/hub.toml` (`../wallpaper/`, prepared by `hub wallpaper`); in `hub.toml` also `processes = true` for a processes' column beside the apps, off by default (followed while the hub runs), `clipboard_size` the clipboard history's bound in MiB (16; `docs/clipboard.md`), `background_stats = false` not to read the card's figures while it is away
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
- The hub draws only when something changed (a key, the pointer, the minute, a reading every 2 s). Do not add a frame loop.
- Swap interval is 0: the surface is below other windows and may never get a frame callback; a blocking swap
  would freeze the daemon.

## Open

- **To think about (mine): the UX of the hub's tools, and unify it** (net, blu, aud, clp, wrk, pic, mus; noted
  2026-12-15). Seen while adding to Bluetooth and sound, as places to start:
  - The head is used differently: the sound's chips pick which list is shown, Bluetooth's at its end turn things on and
    off.
  - What can be done to a row: Bluetooth opens verbs in the head, the sound acts on Enter and on keys of its own.
  - What is in use is said as `connected` (Bluetooth), `default` (outputs, inputs) and `active` (profiles).
  - The mini hub's header differs by tool (`Header`: none for Bluetooth, the two devices for sound, else the machine).
  - A profile does not say whether it has a microphone.
- **Important, fix next: the hub is gone for the rest of the session once every screen goes away** (seen 2026-12-14,
  probably the screen turned off or the lid closed; not reproduced). `hub/src/wl.rs` exits with status 1, `every output
  went away`; the compositor starts it again a second later, it exits with `no outputs` (also `wl.rs`), and after a few
  such tries the compositor gives up (`again` in `compositor/compositor/src/ipc/tools.rs`) until the next login. Likely
  fix: the hub stays alive with no outputs, at start and while running, and makes its surfaces when one appears. The
  log is `~/.local/state/compositor.log`.
- Draft, not built: the hub also drawing the windows of light tools in its own process (`docs/single-instance.md`).
- Not built, launcher speed (figures: `docs/launcher-benchmarks.md`; ideas compared with GNOME Shell), in this order:
  1. Time the parts of the mini hub's first pass (about 250 ms of the first showing, not profiled): icons, fonts, and
     whether the search for fallback fonts (`theme::install`) falls inside it.
  2. Do that pass when the hub starts, without showing the card, so that the first showing is as quick as the rest
     (repeat ones are 16 ms). Compare memory with `just mem` before and after.
  3. Only if the figures ask for it: load icons off the main thread (now read and decoded when a row is first drawn,
     `ui.rs`); look them up in the theme's `icon-theme.cache` instead of checking for files folder by folder
     (`icons.rs`).
  4. Small: watch the app folders instead of listing them at each showing (7.6 ms, after the first frame).
