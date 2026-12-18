# notif

- Popups: SVG and themed icons by name (only PNG in `hicolor` and the pixmaps now), `wp_fractional_scale`, a try on a
  scaled output, the font cost left after the context is dropped (about 4.5 MB, `docs/popup.md`).
- The hub's center is done (`hub/docs/notifications.md`); left of it: `restore` (bring one back as a popup) has no key, and the
  history is only as long as the daemon's `max-history`.
- Pausing the timers while the pointer is over a popup (a `Feedback::hover(id, bool)` and `Center::pause`).
- Sorting (mako's `sort`) and the popups' placement keys: `[look]` is carried through, nothing reads it yet.
- Left out of mako: `on-notify` (exec a command on arrival), `on-button-*`/`on-touch` (the popup's own), sounds,
  `max-icon-size`/`icon-path` (the popup resolves icon names), `format`, `anchor`, `layer`, `output`, `border-*`,
  `default-timeout` per urgency by section name, negated criteria (`!`), the `grouped`/`expiring`/`actionable`
  criteria, `makoctl menu`. `SIGUSR1`/`SIGUSR2` (dismiss, restore) are `notifctl` only.
- The history is in memory: it does not survive a restart of the daemon. Persist it if the center needs it to.
- An `image-data` hint is held as zbus values before it is decoded (some 24 bytes per byte), so a very large picture
  costs memory for a moment; the bus's own message limit (128 MiB) is the bound. A custom deserializer would avoid it.
- The `ActivationToken` signal and `x-kde-*` hints are not handled.
