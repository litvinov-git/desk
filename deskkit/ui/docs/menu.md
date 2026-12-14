# `actions`, `networks`, `outputs`: what takes the apps' place in the hub

Space in the hub. Each is a card (`card::Card`) with a searched list and its own state; it asks and the app does
(`hub/hub/src/menu.rs`), as `tasks` does. The actions' search is open and being typed when they are shown; the sound's
devices start with none, so that the motion keys move (the networks': `networks.md`).

- `actions::Menu`: `ACTIONS` in the order listed, what cannot be taken back last: top, net, blu, aud, clp, wrk, pic, mus,
  screen, lock, logout, reboot, shut. `show` returns the one picked.
- `networks::Networks`: the network, several lists and a form of its own (`networks.md`).
- `outputs::Outputs`: the sound's quick settings, in three lists turned by the chips and `panel`: the outputs, the
  inputs and the cards' profiles (a headset's better sound, or its worse with a microphone). A device is listed with the
  default marked, its volume's slider and mute button; Enter or a click makes it the default; Left and Right (or the
  sideways motions) change the highlighted one's volume by 5%, `m` (`MUTE`) mutes it, both once the search field is
  left. A profile is listed with its card and the one in use marked `active`; Enter or a click puts the card in it. `defaults` says which two are in use, `turn` changes one of them.

Keys follow the desktop's (`hub::unsorted_event`); no sort. Each key is hinted once, and only while it works. The
gallery's `hub actions …`, `hub networks …` and `hub outputs …` specimens show their states.

## Opening without Enter

What is typed opens an entry as soon as it can only mean one (`Opening`, which the app sets on the menu): the only name
that starts so; or, from three letters on, the only name a slip away (`search::typos`: two letters swapped, one wrong,
missing or extra), or the only entry listed (a piece of the description). `lock`, `reboot` and `shut` never do: they
wait for Enter. A slip still lists them. `Opening::letters` is the fewest letters for any of it (1 by default), `at_once` turns it off, `typos` turns
the forgiving off.

`take_rest` then hands the app a `Rest`: what of the name is not yet typed, and an Enter, are to be dropped while they
come quickly (`eats`), so that `net` + Enter typed out of habit does nothing in the tool that has opened. With typos
forgiven the letters come in any order (`nte`), and one slip passes: the key next to an expected one, or the last
letter twice. The hub also waits for `quiet` before `screen`.
