# `deskkit/ui/src/password.rs`

The one look of a typed secret: the lock screen's field, also the grant prompt's, a Wi-Fi network's password and a
Bluetooth PIN. A box (`SIZE`, narrower where the room is) with a padlock, a dot for each character with a still caret,
"Password" (or `hint`) when empty, "Checking…", and an outline in `ERROR` after a failure. It is given only the count,
never a password (`authkit` holds that); `shown` is for a code meant to be read back, a PIN.

- `draw(painter, rect, Field { typed, checking, failed, shown, hint }, palette)`.
- `under(painter, field, layout, caps_lock, battery, palette)`: the pills under it (`UNDER` high): the keyboard layout
  and "Caps Lock" at the left, the battery, if given, at the right.

The gallery's `password field` specimen shows the states.
