# The control protocol

For `notifctl` and for the hub's notification center. The types are in `core/src/wire.rs` (serde, one source of truth),
the blocking client is `notif_core::client`. Nothing here is a D-Bus interface.

## Transport

A stream socket at `$XDG_RUNTIME_DIR/desk-notify-$WAYLAND_DISPLAY.sock` (`notif_core::wire::socket_path`; slashes in
the display name become `_`; `WAYLAND_DISPLAY` unset is an empty name), mode 0600. One JSON value per line, no line
longer than 64 KiB (`MAX_LINE`; a longer one is answered `too-long` and the connection closed). Unknown fields are
ignored by both ends, so either may grow. At most 32 connections at once. The daemon creates the socket after it
holds the bus name, and replaces a stale one of a dead daemon at the next start; a client that cannot connect takes it that no daemon runs.

## Requests and replies

    → {"id":1,"cmd":"dismiss","target":"latest"}
    ← {"id":1,"ok":[7]}
    ← {"id":2,"err":{"code":"not-found","msg":"no notification 9"}}

`id` is the client's, a number, echoed in the reply. Error codes: `bad-json` (answered with the `id` if it could be
read, else 0), `bad-arguments`, `too-long`, `not-found`, `failed`. A request is answered in the order sent.

| `cmd` | arguments | `ok` |
|---|---|---|
| `ping` | | `null` |
| `dismiss` | `target`: `"latest"` (the top one shown), `"all"`, `{"id":N}`, `{"group":N}` (all in N's group; only N without `group-by`) | the ids closed (reason 2) |
| `ui` | `ui`: the card, which is the second tag of the request: `"level"` with `kind` (`"volume"`, `"input"`, `"brightness"`), `percent` (0 to 100) and `muted` (bool, optional) | `null`. A card of the system's own UI, not a notification: shown by the popups for a moment (a level 1.2 s; the next card replaces it) and kept nowhere: no id, queue, history, signal or event. `{"id":1,"cmd":"ui","ui":"level","kind":"volume","percent":42}`; `notifctl level volume|input|brightness up|down|mute [STEP]` is what the volume and brightness keys run: it changes the level with the system's tool (`wpctl`, else `pactl`; `brightnessctl`), then sends this command with the result, and starts the daemon by D-Bus activation if it is not running (`ctl/src/level.rs`). Kinds to come (a device or a network coming up) are more cards of the same command |
| `invoke` | `notification`: N or absent (the top one shown), `action`: key or absent (`default`) | N. Sends `ActionInvoked`, then dismisses unless resident. Error if there is no such action |
| `list` | | `[Info]`: active, newest first (the order of the group-by) |
| `history` | | `[Info]`: closed, newest first, with `reason` |
| `restore` | `notification`: N or absent (the newest) | N: back as a new arrival with its id |
| `mark-read` | `notification`: N or absent (all) | how many changed |
| `clear-history` | | `null` |
| `forget` | `notification`: N | N: removed from the history; an active one is closed first (reason 2) and not kept. `not-found` if it is in neither. What the center's "dismiss" means |
| `mode` | `op`: `"get"`, `{"set":[…]}`, `{"add":m}`, `{"remove":m}`, `{"toggle":m}` | the modes on afterwards |
| `reload` | | `null`; on a broken file `failed` with the message and the old config stays |
| `image` | `notification`: N | `{"width","height","rgba"}`, `rgba` base64 (standard, padded) of `width*height*4` bytes, straight alpha, at most 256 on a side. `not-found` if it has none |
| `subscribe` | | `Snapshot`, then events (below) |

`Info`: `id`, `app_name`, `app_icon` (name or path as sent), `summary`, `body` (as sent: markup included, read it with
`notif_core::markup`), `urgency` (`low normal critical`), `category`, `desktop_entry` (without `.desktop`), `actions`
(`[{key,label}]`, `default` has no button), `time` (unix seconds of the first arrival), `read`, `value` (0 to 100),
`group` (opaque, equal for the members), `has_image`, `image_path`, `transient`, `resident`, `visible` (on screen now),
`reason` (history only: `expired dismissed closed undefined`).

## Subscribing

`subscribe` answers `{"id":N,"ok":{"active":[Info],"history":[Info],"modes":[…]}}`, taken in the same turn in which
the connection starts to receive events, so no event falls between the snapshot and the stream. After it the
connection is for events only: it takes no more requests (open a second connection to ask). Events have no `id`
and an `event` key:

| `event` | fields | when |
|---|---|---|
| `added` | `notification: Info` | a new one, or one restored from the history |
| `replaced` | `notification: Info` | the same id with new content (unread again) |
| `closed` | `id`, `reason` | it left the active ones; if it was kept, the history has it now |
| `read` | `ids`, `all` | marked read (only if something changed) |
| `invoked` | `id`, `action` | an action ran; `closed` follows unless resident |
| `mode` | `modes` | the modes on changed |
| `shown` | `ids`, `waiting` | what is on screen changed: the ids in order, and how many wait |
| `history-cleared` | | |
| `forgotten` | `id` | removed from the history by `forget` (an active one is first `closed`) |
| `reloaded` | | the config was read again (what is visible may have changed: a `shown` follows if so) |
| `level` | `kind`, `percent`, `muted` | a level was shown (`ui level`): the machine has this level now. The hub follows it for its sliders instead of reading the level back |

A client that falls behind is dropped: a line that cannot be written at once ends the subscription (the daemon never
waits for a client). Reconnect and take the snapshot again. The center should do that on any read error.

## For the center

Keep the snapshot, apply the events (`added`/`replaced` upsert in `active`, `closed` moves the id to the front of
`history` by asking `history` again if the reason matters, `read` flags, `mode` and `shown` replace). Act with requests
on a second connection. Do not poll: nothing ever needs it. The center is a client like `notifctl`; it must not draw
popups.
