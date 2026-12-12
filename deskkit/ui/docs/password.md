# `deskkit/ui/src/password.rs`

The password field of the lock screen and the grant prompt: a box of `SIZE` with a dot for each character, "Password"
when empty, "Checking…", and an outline in `ERROR` after a failure. It is given only the count, never the password
(`authkit` holds that). `draw(painter, rect, Field { typed, checking, failed }, palette)`.
