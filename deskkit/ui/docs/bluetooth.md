# `deskkit/ui/src/bluetooth.rs`

The Bluetooth devices in the apps' place, on `hub::card`: the saved ones and those a scan finds. `Devices` is the state
and the drawing; it asks (`Act`) and is told what came of it (`Event`), as `networks` is. The hub's side is
`hub/docs/bluetooth.md`.

## The list

Connected devices first, then saved (paired or trusted), then new; by name within each, so that a scan does not shuffle
the list under the highlight. The highlight stays with its device when the list changes. A row: the glyph of its kind
(BlueZ's icon name, `Kind::from_icon`), the name, `connected` / `saved` / `new`, and at its end the battery (in the error
colour at 15% and under) or, for one a scan hears, a bar of how well.

## Keys

The search is open from the start, as in the hub's other lists. Once it is left (Esc): `s` scans or stops, `o` turns the
adapter off or on (the chip says which), both also chips at the head's end.

Enter or a click does the obvious thing: a new device is paired (then trusted and connected), a saved one connected, a
connected one opens its verbs. The options key or a right click opens the verbs of any:

| Verb | Key | Offered for |
| --- | --- | --- |
| Pair | `p` | new |
| Connect | `c` | saved, new |
| Disconnect | `d` | connected |
| Trust | `t` | saved and connected; the chip is filled while trusted, and toggles |
| Forget | `x` | saved and connected |

Forget asks first, in the head: `x` again or the chip forgets, Esc or "Cancel" does not. Enter and a held key do not,
and the confirming chip is at the other end of the head from the one that asked, so a double click forgets nothing.

Nothing is begun while something else is being done. While pairing, Esc (or "Cancel") calls it off.

## Pairing's questions

They take the list's place, and every key (`asking`, which the hub treats as typing):

- a PIN (up to 16 characters) or passkey (up to 6 digits): typed where the search was, Enter sends, Esc refuses;
- "Does X show this number?", "Allow X to pair?": `y` or `n` (or Esc). Enter answers nothing, as it may be the press that
  began the pairing, repeated;
- a code to type on the device, with how much of it has been typed: Esc calls the pairing off.

## `info`

The adapter's state and each connected device with its charge, as (name, value), for a view with no machine panel. Empty
until something has been reported.
