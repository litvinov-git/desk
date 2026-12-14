# The Bluetooth tool

`deskkit::bluetooth` (its look and keys, `deskkit/ui/docs/bluetooth.md`), `src/tools/blu.rs` (the glue) and `src/blu.rs`
(BlueZ over D-Bus).

## The backend

A thread per open tool, with its own connection to the system bus; it ends when the tool is put away and what was asked
is done. Another thread reports BlueZ's signals, after which the objects are read again (`GetManagedObjects`, never
starting BlueZ), 150 ms after the first change. What takes a while (pair, connect, disconnect, forget, power) runs on a
thread of its own.

- **Scan**: on opening, for 30 s, unless a headset or speaker is connected (a scan breaks up its sound); asked for, for
  60 s. It stops before pairing or connecting, and when the tool is put away. BlueZ also ends it if the hub dies. The hub
  being covered by windows does not put the tool away, hence the time limits.
- **Names** of devices are anyone's to choose: control and direction characters are dropped and the length is cut.
  Strangers with no name are not listed (a scan finds many).
- **Power**: `Adapter1.Powered`. With a soft rfkill block, `rfkill unblock bluetooth` first (`/dev/rfkill` must be the
  user's to write, else the error is shown). A hard block is only said.
- **Pair**: register the agent, `Pair`, then `Trusted = true` and `Connect`. Trusting lets the device reconnect and use
  its services without asking; `t` takes it back.

## The agent

`org.bluez.Agent1` at `/desk/hub/agent`, capability `KeyboardDisplay`, registered before a pairing and gone with the
connection. It is never made the default agent: BlueZ asks it only about pairings begun here, so a pairing that another
device starts is left to whatever else serves the system. It refuses a caller that is not BlueZ and a device that is not
the one being paired. PINs are not logged.

Putting the tool away during a pairing calls it off: nothing is confirmed unseen.

## Testing

`src/blu/tests.rs` runs the backend against a mock BlueZ on a `dbus-daemon --session` of its own, with a stand-in rfkill
directory and program; skipped where there is no `dbus-daemon`. Not tried against real hardware: never do that from a
test.
