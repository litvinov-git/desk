# `deskkit/ui/src/tasks.rs`

The hub's third column: the machine's processes (every one that holds memory, from `system::Reading`), by the processor or
by memory, searched, sorted and ended.

`Tasks` is its state: a `Prompt` of its own, the order, the process the highlight is on and the open actions.

- `event(event, keys) -> (Option<Act>, help)`: a key while the column has the focus. It is a list like any other
  (`routing::list_event`): moves, `f` search (name and pid, best match first), `s` sort (`c` cpu, `m` memory, `i` invert),
  Esc. Returns the action asked for, and whether the keybinds list was.
- `show(ui, rect, scale, unit, reading, focused, pointed) -> Option<Act>`: the head and the list. The head reads the
  number of tasks and the uptime; the search, the sort guide, the actions of a process or an error take their place. The
  glyphs over the two columns order by a click.
- Enter, a click or the options key on a process opens its actions: `t` terminate, `x` kill (`ACTIONS`), or a click on
  one. No single key ends a process, and neither letter is one that moves or searches. Esc closes them, a move closes them
  and moves.
- The highlight belongs to a process: when a new reading sorts the list again it goes with it. Without a move or the
  pointer it stays on the first row.
- `Act { target: Target { pid, started, name }, signal }` is only a request: the app sends the signal, and checks that the
  pid still has that start time. `fail(text)` shows what went wrong until the next key.
- `ask(process)`, `leave()`, `reset()`: open the actions, close them (the focus left), start afresh (the order stays).
