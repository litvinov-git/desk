# `deskkit/ui/src/clips.rs`

The clipboard's history, the hub's `clp`: a card in the apps' place (`card::Card`), with its own state; it asks and the
app does (`hub/hub/src/tools/clp.rs` over `hub/hub/src/clips.rs`, which holds the history).

## What is shown

- The entries, newest first: a text in one line (whitespace collapsed, cut with "…"), with its line count or, from 1 kB,
  its size; a picture small, with its size in pixels. The highlighted row has a `Delete` button in place of that.
- The highlighted entry whole (the start of a long text; the thumbnail of a picture) with its size at the foot: under
  the list where the list's room is at least 520 units high (the hub's column), beside it where it is only wide enough
  (the mini hub's card), not at all where it is neither.
- The head line: "Newest first" and `Clear`; while clearing is being asked, the question with `Yes` and `No`; why nothing
  is recorded, if so.
- Empty: "Nothing copied yet", "Nothing found", "No history" (nothing is recorded).

## Keys

The desktop's (`hub::unsorted_event`: no sort). The search is open from the start.

| Key | Does |
| --- | --- |
| Enter, click | puts the entry back on the clipboard; the app ends the visit |
| Delete | deletes the highlighted entry, also while the search is typed |
| `d` | the same, once the search is left (while it is typed, letters type) |
| Shift+Delete, `c` | asks whether to clear all |
| `y`, `n` | the answer; Esc and a move also say no |

Enter is not a yes and the key that asked is not one either, so nothing is cleared by a double press. A held Delete or
`d` deletes one entry.

## Search

Every word of the query must be in the entry's text as written (the first 64 KiB of it), a word with a capital in that
case; the order stays newest first. Not `search::fuzzy`: abbreviations over long texts match almost anything, and a
history is read by when. A picture is found as `image 1920x1080`.

## Types

`Clip` (`Clip::text`, `Clip::image`), `Event::{Listed, Off}` from the app, `Act::{Take, Delete, Clear}` to it. `Clip`'s
`Debug` never prints what was copied.

Gallery: `hub clips …` and `hub mini clips`.
