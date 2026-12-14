# The network tool's backend (`hub/hub/src/net.rs`, `net/`)

NetworkManager over D-Bus (zbus, the system bus). One thread while the tool is shown: it takes `deskkit::networks::Act`s,
answers with `Event`s, and reads everything again after each and every 4 s (telling only what changed).

- `net.rs`: the reading of the lists and the doing of what is asked. Joining is watched until the connection is up, fails,
  is given up, or 30 s pass (180 s for "Wait"). A device asking for a password for 3 s means nobody has the right one
  (the hub registers no secret agent).
- `net/nm.rs`: the calls. `net/settings.rs`: NetworkManager's settings as a `Profile` and back.

## Secrets
- They travel inside the settings over the system bus; never in a program's arguments, never logged; `Act`, `Profile` and
  `Secret` print none.
- Stored secrets are never read for showing: the form only knows from the `*-flags` that there is one.
- NetworkManager's `Update` drops secrets that are not in what it is given, so saving first reads them (`GetSecrets`), puts
  them back and saves; if they cannot be read, nothing is saved. They are in the hub's memory for that moment.
- A network that is not saved and fails on its password is deleted again. One that fails otherwise stays saved (as
  `nmcli` does), for "Retry" and "Forget".

## Not done
No secret agent (secrets set to "ask every time" cannot be answered: store them by editing), no QR sharing, no connection
sharing settings, zones, all-users permissions, 802.1X certificates held inside the connection, or more than the first
WireGuard peer (the others are kept). Importing a VPN file runs `nmcli connection import` (only the path on its command
line).

## Testing
`net/mock.rs` is a stand-in NetworkManager on a `dbus-daemon` of the test's own; `net/tests.rs` runs the thread against it.
Nothing touches the real one. Not tried against a real NetworkManager: joining, saving and the secrets' merge behave as its
documentation says, no further.
