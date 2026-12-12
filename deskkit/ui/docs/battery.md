# `deskkit/ui/src/battery.rs`

The one battery indicator, for the hub and the lock screen. Drawn with a painter, so it works without a `Ui`.

- `draw(painter, right, battery, size, quiet, background)`: the percentage and a gauge ending at `right`, in `quiet`;
  `password::ERROR` at 15 % or less while unplugged; a bolt edged in `background` while plugged in.
- `width(painter, battery, size)`: the room it takes, for laying out beside it.
