# `windows`: the open windows

The hub's `wrk`: a card (`card::Card`) with the open windows, searched by title and application id, each a row
(`hub::beside_row`) with its icon, title, application id and, where known, its workspace; the focused one says so.

- Enter or a click: `Act::Focus`. The app ends the visit.
- Delete (also while typing), `c` once the search is left, the "Close" chip in the head, or a middle click:
  `Act::Close`. The window stays listed until the backend reports it gone.
- The highlight stays on its window when a new list orders them differently.
- `show` takes the icons from the app: a closure from application id to texture; without one, the first letter.

States (gallery: `hub windows …`): listing, listed, none, nothing found, failed (one line in the head), and `small`, a
700x400 area.
