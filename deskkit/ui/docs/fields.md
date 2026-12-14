# `deskkit/ui/src/fields.rs`

Inline fields: a list of rows, each a name and a value, edited where it stands. For settings (the network tool's
connections first). The app builds the `Row`s from its data every frame and gets back a `Change` naming the row's place;
`Fields` keeps only the highlight (`prompt`, `Prompt::lit`) and the text being typed.

| `Value` | Enter or a click | Left and right |
| --- | --- | --- |
| `Text`, `Secret` | types into the row | |
| `Choice` | the next option | the one before, the next |
| `Switch` | flips | flips |
| `Button` | `Change::Press` | |
| `Info` | | |
| `Heading` | the highlight passes it | |

- Moves, Enter, `?` and Esc follow the desktop's (`routing::command`); j and l do what the left and right arrows do.
  Scrolling, the pointer and clicks are `items::list`'s.
- Typing (`typing()`): every key is the field's, so the app must send all of them here. Enter takes the text, Esc leaves it
  as it was, Up and Down take it and move on; a click elsewhere takes it. Left, Right, Home, End, Backspace (Ctrl: all
  before the cursor), Delete and pasting work. There is no selection.
- A `Secret` starts empty, is drawn as dots, is returned as `fields::Secret` (printed as `Secret`, overwritten when
  dropped) and is never put into a row again: the row says how many characters wait (`typed`), else whether one is
  stored (`saved`). The text also passes through egui's events, which are not wiped.
- `Row::wrong` draws the name in the error colour.

`event` acts on keys by itself; `show` draws the rows into a rectangle and returns what a click changed. Sizes are the
hub's (`pen`), with no mockup draft yet. The gallery's `hub connection …` specimens show the states.
