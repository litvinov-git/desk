# `deskkit/ui/src/networks/`

The network tool, in the apps' place (or the small hub's body: any rectangle). It asks (`Act`) and is told (`got(Event)`);
what does it is `hub/hub/src/net.rs`. `model.rs` has that plain data, `mod.rs` the state and keys, `view.rs` the drawing,
`form.rs` which rows a connection's settings have.

## Lists
`v` (the keymap's view key) or the chips at the head step through them; Esc with nothing searched for goes back to Wi-Fi.
The search is open and typed when shown; the letters below work once it is left.

- **Wi-Fi**: the networks in reach. Enter or a click joins one; on the one in use it opens its verbs. `r` scans again,
  `a` adds a connection (also one to a hidden network), `o` switches the radio on while it is off.
- **Saved**: every saved connection. Enter or a click opens its verbs.
- **Links**: the Wi-Fi and networking switches, the VPNs (Enter brings one up) and the devices.

The options key or a right click opens the verbs of an item: `c` connect, `d` disconnect, `e` edit, `x` forget. While
something is being connected the head has `c` Cancel. A network that could not be joined offers `r` retry, `w` wait
(retry, much longer), `e` edit and `x` forget. Forgetting asks first, here and in a connection's settings: `x` again or
the chip forgets, Esc or "Cancel" does not. A password is asked for in the search's place as dots.

## A connection's settings
`Profile`: text values by `Field`, typed secrets apart, which secrets are stored, and which fields were changed: only
those are written. Rows come and go with what is chosen (security, EAP method, IP method). Keys, when no field is being
typed into: `s` save, `c` connect (saving first), `x` forget; Esc goes back, and with unsaved changes says so and goes
back the second time. An enterprise network opens this instead of asking a password. "Add" also makes wired and WireGuard
connections and imports a VPN file.

## Search and panels

The search is open at first, and closes when the first list of networks shows one that is joined, if nothing was typed.
Shift with left or right (`panel`) goes to the list before or after.
