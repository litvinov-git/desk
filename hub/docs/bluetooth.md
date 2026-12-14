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

- **Visible**: `v` or the chip sets `Adapter1.Pairable` and `Discoverable` for 3 minutes, so that a phone can find this
  machine and pair from its side. It ends sooner with the chip, with the adapter off, or with the tool put away.
- **Auto**: the chosen devices are kept by the end of their object path (the address) in
  `$XDG_STATE_HOME/hub/bluetooth-auto`. A thread of the running hub (`src/blu/auto.rs`), whether or not the tool is
  open, calls `Connect` on each that is paired and not connected, 5 s after the hub starts and every minute after. With
  none chosen it only reads that file. One disconnected from the tool is left so until it is connected again, here or by
  itself, or the hub restarts; one disconnected from its own side is tried again. Trying a device that is away pages it
  for a few seconds, which can be heard on a Bluetooth headset that is playing.

## The agent

`org.bluez.Agent1` at `/desk/hub/agent`, capability `KeyboardDisplay`, registered before a pairing and gone with the
connection. BlueZ asks it about pairings begun here. It is made the default agent only while the machine is visible, and
unregistered when that ends, so a pairing that another device starts is otherwise left to whatever else serves the
system. It refuses a caller that is not BlueZ, a device that is not the one being paired, and, with none being paired,
whatever is asked while the machine is not visible or while another device's question is open. Nothing is agreed to
unasked. A device that paired from its side with the user's yes (or had a code typed) is then trusted; a yes to one
service trusts nothing. PINs are not logged.

Putting the tool away during a pairing calls it off: nothing is confirmed unseen.

## Testing

`src/blu/tests.rs` runs the backend against a mock BlueZ on a `dbus-daemon --session` of its own, with a stand-in rfkill
directory and program; skipped where there is no `dbus-daemon`. Not tried against real hardware: never do that from a
test.
