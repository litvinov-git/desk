# `deskkit/ui/src/mini.rs`

The mini hub: a card the size of a large launcher (`SIZE`, 760x580) over the windows. A header of 150 and under it the
card that takes the apps' place in the hub (`hub::apps_card`, `actions::Menu`, `tasks::Tasks`, the tools'), drawn into
a smaller rectangle. The ground's colour with a thin border, round corners, a thin line under the header; no wallpaper. Drafted in
`deskkit/mockup/free/mini.html`.

- `areas(rect) -> Areas { card, head, body }`: the card in the middle of `rect`, smaller only where `rect` is. A larger
  screen does not make it larger.
- `DIM`: what the screen around the card is covered with (black, half); the app puts it on its own surface.
- `frame(ui, areas)`: the card. Nothing outside it is painted, so the surface behind stays clear.
- `brief(ui, areas, Brief)`: the header with the time and date, then the battery (left out on a machine without one), the
  processors, the memory and the network in use (`Connection`; "Offline" without one).
- `info(ui, areas, time, date, pairs)`: the header when a tool says something about its subject: the clock stays, and in
  place of the figures its (name, value) pairs, up to three in a row (four where more than six), two rows at most, values
  cut with "…".
- `keys(ui, areas, keymap, sorts, processes)`: `hub::keys`' list over the whole card, in two columns.

The list under the header is the big hub's list (`hub::apps_card`, `card::Card`), with no title; its search field is hidden until used.

Gallery specimens: `hub mini`, `hub mini search`, `hub mini bare`, `hub mini info`, `hub mini info long`, `hub mini keys`.

## Headers of tools

`cores` is the header over the processes: the clock rate, temperature, load and uptime, and every processor's load as a bar (`widgets::cores`, as the hub's machine column), its figure under it up to 16 of
them.
`sound` is the one over the sound devices: the output and the input in use (`Sound`), each with its mute button and its
volume's slider (`card::Level`); it returns what one of them asks for. Both keep the clock at the left.
Some tools have no header at all: the app draws their card in `Areas::card`.
