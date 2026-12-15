# Hub: TODO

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

Limits of what is built: "Not done" in [overview](docs/overview.md) (fractional scale, recents,
localized names) and in [network](docs/network.md) (secret agent, QR sharing and more; not tried against a real
NetworkManager). How the hub becomes a portal to all the tools: [../TODO.md](../TODO.md).
