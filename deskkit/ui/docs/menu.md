# `actions`, `networks`, `outputs`: what takes the apps' place in the hub

Space in the hub. Each is a card (`hub::card`) with a searched list and its own state; it asks and the app does
(`hub/hub/src/menu.rs`), as `tasks` does. The search is open and being typed when one is shown.

- `actions::Menu`: `ACTIONS` in the order listed, what cannot be taken back last: top, net, audio, screen, lock, reboot,
  shut. `show` returns the one picked.
- `networks::Networks`: the network, several lists and a form of its own (`networks.md`).
- `outputs::Outputs`: the sound's outputs, the default marked; Enter or a click makes one the default.

Keys follow the desktop's (`hub::unsorted_event`); no sort. Each key is hinted once, and only while it works. The
gallery's `hub actions …`, `hub networks …` and `hub outputs …` specimens show their states.
