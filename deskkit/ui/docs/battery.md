# `deskkit/ui/src/battery.rs`

The battery indicator of the lock screen (the hub's panel shows the battery as a meter, `monitor.md`). Drawn with a painter, so it works without a `Ui`.

- `draw(painter, right, battery, size, quiet, background)`: the percentage and a gauge ending at `right`, in `quiet`;
  `password::ERROR` at 15 % or less while unplugged; a bolt edged in `background` while plugged in.
- `width(painter, battery, size)`: the room it takes, for laying out beside it.
