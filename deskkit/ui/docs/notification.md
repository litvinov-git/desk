# `deskkit/ui/src/notification.rs`

Notifications: the popup card, the stack of popups at the top centre of the screen, and the notification center, a column
of the big hub. Ported from `deskkit/mockup/free/saved/notifications-images.html` (the popup) and
`deskkit/mockup/free/hub-notifications.html` (the center), the looks the user picked. Data in, events out: the module has its
own model and knows no daemon; the hub's adapter maps the daemon's types (`hub/docs/notifications.md`).

## The card

One card for the popup and the center: black ground, a 1 px edge, the theme's radius, padding 11, text and, at the right, the
picture. From the top: the app's name (12, upper case, dim) with the time at the right; the title (14, medium, up to two
lines); the body (12.5, dim, up to two lines); a bar (6 px) for `progress`. `Urgency::Critical` is a dot before the name.
The picture is 56 px square, rounded 6, in a thin line; `Image::round` (a face) makes it a circle. A picture comes as RGBA
(`Image`) and is cropped to a square from its middle; `Textures` keeps the textures, one per notification.

- `Notification { id, app, time, title, body, urgency, image, progress, expiry, unread, group, actions }`: `time` and `group`
  are as written ("3 m", "Today"); `expiry` is how much of its time is left (a 1 px line along the popup's bottom edge, popups
  only); `unread`, `group` and `actions` are the center's.
- `popup(ui, n, texture) -> Response` (300 wide; a click is the response's), `popup_height(ui, n)`.
- `stack(ui, area, shown, more, textures) -> Option<u64>`: the popups, newest first, at the top centre of `area`, 10 px apart,
  24 from the top, with a "+ N more" line when `more` were left out; returns the one clicked. `stack_height` is what a
  surface for it needs and `stack_rects` is where its cards are (the surface's input region, a pointer's hit test). A popup has no key hint and no action pill: it is seen, and a click opens it.

## The center

`Center` is a card of the hub's tools (`card.md`): its search, a head line, the list, the foot. Like the clipboard it asks
(`Act`) and is told (`Event`).

- The list is `items::list_measured` (rows as high as their card) of the same cards, newest first. A group's first card
  carries the group's head (`TODAY`, `YESTERDAY`, with its count); a search lists by match and has no heads. Unread cards
  have the normal edge and a medium title, read ones the thin line colour and a regular, softer one; the highlighted one a
  brighter edge. The highlight goes with its notification when a new list comes.
- The head line is the do-not-disturb switch (a click or `d`); no title is over the list. The search field is hidden until
  used (`f`; the center's letters are keys, so it is not typed into at once).
- Keys, while the list has the keys and no search is typed: Enter or a click opens (`Act::Open`, and it is read), `x` dismisses,
  `r` reads, `c` clears all after a question (`y`, `n`), `d` turns do not disturb on and off. Dismiss is X because D is do not
  disturb; Clear says "Clear all" as the draft does. The foot's pills (Find, Open, Dismiss, Read, Clear all, Help) are the
  only key hints; Enter, being a key one can guess, has none written (`hub::hints`).
- The highlighted card carries its own actions as pills (`Notification::actions`), called by `action_keys`: the first letter of the
  name that nothing else uses (the center's keys, the keymap's search, sort and motion keys, `q`), else a digit. A click or the
  letter gives `Act::Invoke { id, action }`. Only the highlighted card has them, and only while the center has the keys.
- While the center has no keys, a highlight on the first card stays on the first (the newest), so the center opens on the newest; with the keys it goes with its notification, so a key never acts on a card that was not seen.
- `Event::Listed { items, dnd }` is the whole list again; `Event::Off(why)` says there is no service and drops what was listed (the text is shown in its place).
- `Act`: `Open`, `Dismiss`, `Read`, `Clear`, `Invoke`, `Dnd(on)`. The center has done them on its own list already (a
  dismissed card is gone); the next `Listed` is the truth.
- `key_pairs()` is what the `?` list says of them.

Gallery specimens: `notification popup` (plain, long, critical, picture, face, cover, progress, time left), `notification stack`,
`notification stack one`, `notification center` (by time, unread and read, actions in the highlighted card), `… selected`,
`… critical`, `… away` (no keys), `… long`, `… dnd`, `… search`, `… typed`, `… nothing found`, `… clear`, `… empty`, `… listing`,
`… off`, and the hub with it, `hub notifications` and `hub notifications processes`.
