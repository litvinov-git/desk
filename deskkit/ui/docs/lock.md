# `deskkit/ui/src/lock.rs`

The lock screen's picture: `lock::draw(painter, screen, &Content)`. Ported from `deskkit/mockup/free/lock-classic.html`,
on a black ground of its own (`theme::oled`), in `Palette::desk()` (it does not read the theme file). It only paints: `desk-lock` fills `Content`, holds the typed
password and decides when to unlock. Gallery specimens `lock screen`, `lock typing`, `lock checking`, `lock failed`, `lock wallpaper`.
With `Content::wallpaper` the black ground is left out: the caller has put a picture there (`lock/docs/design.md`).

In the middle of the screen, on black or the wallpaper (where the date is in the brighter text colour):

- the time, large, and the date;
- the field: a lock, a dot for each character (18 at most) with a still caret, "Password" or "Checking…". Its border is lighter while typing and red after a failure;
- under it the keyboard layout (cut with "…" when long) and "Caps Lock" at the left, the battery at the right ("plugged
  in" on a charger, red at 15 % or less without one). What is not known is left out;
- under those the last error, wrapped.

What is above the field never moves. The field and the pills under it are `password.md`'s, the same as the grant
prompt's.
