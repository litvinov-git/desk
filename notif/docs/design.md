# Design

`desk-notify` is mako's behaviour with this desktop's shape: TOML like the other `desk` tools, a wire format like the
compositor's, a seam for popups of its own. Mako is the reference: where it is silent or the choice is free, this file
says what was decided.

## The pieces

```
 apps ──D-Bus──▶ desk-notify (main loop, owns the Center) ──Presenter──▶ popups (to write)
                    ▲   │                                      ▲  │
 notifctl, hub ─socket──┘ subscribe events                     └──┘ Feedback
```

One thread owns all the state (`notif_core::Center`) and sleeps on one channel with a timeout of the next expiry. D-Bus
calls, control connections and the presenter's feedback are messages on that channel. Nothing else wakes the process.
The D-Bus methods are `async` and only await the loop's answer, so the bus's executor is never blocked; signals are
sent from the loop.

## What follows mako

- The interface: `Notify` (with `replaces_id`), `CloseNotification`, `GetCapabilities`, `GetServerInformation` and the
  signals `NotificationClosed` (reasons 1 to 4) and `ActionInvoked`. Capabilities claimed: `actions`, `body`,
  `body-markup`, `icon-static`, `persistence`, `x-canonical-private-synchronous`.
- Timeouts: -1 is `default-timeout`, 0 is never, `ignore-timeout` forces the default. A timer starts when the
  notification arrives, also for those waiting for room (as in mako).
- Replacement by `replaces_id`, and by `x-canonical-private-synchronous` among the same application's notifications. A
  replaced notification keeps its id, its place in the list and its time, restarts its timer and is unread again; no
  `NotificationClosed` is sent for it. A `replaces_id` that is not active is a new notification with a new id.
- `urgency`, `category`, `desktop-entry`, `transient` (never kept in the history), `resident` (stays after an action),
  `value` (progress), `image-data`/`image_data`/`icon_data`, `image-path`, the app icon.
- Rules: sections with criteria (`app-name`, `urgency`, `category`, `summary`, `body`, `desktop-entry`, `mode`) and
  the keys `default-timeout`, `ignore-timeout`, `ignore`, `invisible`, `history`, `markup`, `actions`, and the global
  `max-visible`, `max-history`, `group-by`. A later matching rule overrides an earlier one key by key (mako applies
  them in file order too).
- `ignore` drops a notification on arrival (mako has no such key; it is in the brief); `invisible` is mako's: kept
  and counted, not shown.
- Modes: a set of names, `default` on at the start; criteria `mode=`; `notifctl mode` with `-s -a -r -t` as in
  `makoctl mode`. Do not disturb is a mode, not a flag.
- `makoctl`: `dismiss` (`-a`, `-g`, `-n`; the default is the top one), `invoke`, `restore`, `list`, `history`, `mode`,
  `reload`. Added: `read`, `clear` (the history), `watch` (the events).
- `max-visible`, `group-by` (members of a group are together, groups ordered by their newest member), the markup
  subset of the specification, `history` and `max-history`.

## Where it differs, and why

- **TOML.** A mako section `[app-name=Spotify urgency=low]` is `[[rule]]` with `match = { app-name = "Spotify",
  urgency = "low" }` and the keys beside it; `[mode=dnd]` is `[mode.dnd]` (the same as a rule with `match = { mode =
  "dnd" }`). A criterion is a string compared as a whole or `{ regex = "…" }`; mako's `!`-negation is not there.
  Unknown keys and criteria are errors that name the rule. A broken file stops the start; on `reload` it keeps the
  old config and says why.
- **Built-in rules**, written out in `resources/notif.toml`: a critical notification does not expire by itself
  (mako's default is the same 5 s for all), and `do-not-disturb` is known: it keeps everything but critical ones out
  of sight (in mako the user writes that section). A top-level `default-timeout` in the file comes after the built-in
  critical rule and so wins over it; add a `match = { urgency = "critical" }` rule after it to keep critical ones.
- **Invisible is not lost.** What a mode hides stays in the queue, unread, expires like the others and lands in the
  history, so the center shows what came while you were away. Turning the mode off shows what has not expired.
- **Read and unread** (mako has none): a notification is read after the user dismissed or invoked it, or the
  application closed it; expiry leaves it unread; `notifctl read` and the center's `mark-read` set it.
- **History** is bounded by `max-history` (default 50, mako 5), newest first, with the reason for closing and the
  read flag. `ignore`d, `transient` and `history = false` notifications are not in it. `restore` takes one back with
  its id as a new arrival.
- **The control socket** is a stream with JSON lines (the compositor's shape), not mako's D-Bus interface
  (`fr.emersion.Mako`): the center needs a subscribe stream and a snapshot, which a line protocol gives with no
  dependency. The socket is per Wayland display, like the hub's, in the runtime directory with mode 0600.
- **Look is not here.** The daemon decides what is shown and in what order; the popups draw it. Keys such as
  `anchor`, `border-*` or `format` do not exist. `[look]` is kept in the config for the popups.
- **Not replaced, not replaceable.** The name is requested without `ReplaceExisting` and without `AllowReplacement`:
  with another daemon running it exits with a message; a second `desk-notify` is refused the same way. That is the
  single instance; the socket is bound only after the name is held.

## Left out

See `../TODO.md`: `on-notify` (running commands), sounds, mako's formatting and layout keys, negated criteria,
`makoctl menu`, pausing on hover, a persistent history.

## Time

`notif_core::Now { mono, unix }`: `mono` (milliseconds) is the daemon's own monotonic clock from its start and drives
the timers; `unix` stamps the history. The `Center` never reads a clock. A suspended machine therefore does not expire
things early (the monotonic clock stops on most kernels' suspend) and does not wake the daemon.
