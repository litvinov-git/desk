# `deskkit/ui/src/tasks.rs`

The hub's third column: the machine's processes (every one that holds memory, from `system::Reading`), by the processor or
by memory (the default), searched, sorted and ended. The search is open from the start (`type_at_once`: its field appears with the first letter typed or `f`; hidden, the column names and the list start higher) and typed into when the column has
the focus (Esc leaves it, for `s` and the motion letters).

`Tasks` is its state: a `Prompt` of its own, the order, the process the highlight is on and the open actions.

- `event(event, keys) -> (Option<Act>, help)`: a key while the column has the focus. It is a list like any other
  (`routing::list_event`): moves, `f` search (name and pid, best match first), `s` sort (`c` cpu, `m` memory, `i` invert),
  Esc. Returns the action asked for, and whether the keybinds list was.
- **Memory** is each process's share (PSS): a page that several have is divided among them. The app reads it while the
  list is shown (`system::split`) and hands it over with `got`; until then, and for processes it may not read, the
  resident memory is shown.
- **Libraries apart** (off by default): `l` in the sort guide (`LIBRARIES`), or the "Libs" pill there, beside "Invert". Each shared
  library is a row with how many processes have it, the small ones one row together, and no process's memory has them.
  While `split` is set the app reads with the libraries apart; until that arrives the head says it is being read. Nothing
  can be done to a library's row. It stays through `reset`.
- `show(ui, place, reading) -> Option<Act>`: the card:
  the search box, which says while empty how many tasks there are (the uptime is in the monitor's "System" title and the
  mini hub's `cores` header), the columns' names (a click on CPU or Memory orders by it; the one in use has an
  arrow), the list with each process's load as a bar (full at a tenth of all processors), and the keys that work now at its foot
  (`hub::foot`; none while the actions are open: they carry their own). While `s` is pressed the names carry their keys
  (not the order in use, unless that undoes its inversion); the actions of a process or an error take the names' place.
- Enter, a click or the options key on a process opens its actions: `t` terminate, `x` kill (`ACTIONS`), or a click on
  one. No single key ends a process, and neither letter is one that moves or searches. Esc closes them, a move closes them
  and moves.
- The highlight belongs to a process: when a new reading sorts the list again it goes with it. Without a move or the
  pointer it stays on the first row.
- `Act { target: Target { pid, started, name }, signal }` is only a request: the app sends the signal, and checks that the
  pid still has that start time. `fail(text)` shows what went wrong until the next key.
- `ask(process)`, `leave()`, `reset()`: open the actions, close them (the focus left), start afresh: an empty search, the order stays.
