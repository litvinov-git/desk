# authkit: the user's password

Used by the lock screen (`lock/`) and the grant prompt (`compositor/prompt/`). `src/pam.rs` checks a password with PAM
(`system-auth`, own FFI, wipes the password); `src/entry.rs` is what the typed keys do, unit tested.

- Keep it narrow: no drawing, egui or Wayland, no decision about what a correct password allows, nothing stored.
- Never leave a stand-in PAM rule in the tree (`../lock/docs/design.md` says how to test without risking the account).
- `just authkit::check`; a change here is also checked with `just lock::check` and `just compositor::check`.
