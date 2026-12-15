# Compositor: TODO

- The grant indicator and revoke key ([control](docs/control.md)).
- A real `screenshot` command (`cctl screenshot` only checks the `capture` scope, then runs `desk-screenshot`).
- True toplevel capture, for window screenshots and sharing a single window.
- A short gap can still show what is behind the windows when one is closed: the others grow before they have redrawn.
  Opening one is fixed (`configure_new`, [architecture](docs/architecture.md)). A fix would keep the old frame until the
  clients have committed their new size, with a timeout. Ask the user whether it bothers them.
- Possible: lock before suspend.
- Not implemented (the list is in the [README](README.md)): monitor scaling and output management, fractional scale,
  touch and tablets, input methods and virtual keyboards, idle notification and inhibit, presentation-time, gamma
  control.

Undecided questions about the grants: "Open questions" in [control](docs/control.md).
