# desk-files

A file manager in the terminal: the current directory as a list, hidden files included, broot's verbs, and selection by
typing labels.

## Start

    just files::install                       # builds the package and installs it (sudo for pacman)
    source /usr/share/desk-files/fm.sh        # in ~/.zshrc or ~/.bashrc: the `fm` function
    fm [directory]

`fm` is `desk-files` able to change the shell's directory (`cd`, `alt-enter`), as broot's `br` is. Without it everything
else works. `desk-files --shell-function` prints the function; `--outcmd FILE` is what it uses.

## The input line

    filter /labels :verb arguments

Every part is optional.

- **Typing filters** the list (fuzzy: the letters in order, without case). The best match is highlighted. `\ `, `\:`
  and `\\` write a space, a colon, a backslash.
- **`/` selects by label.** `/ag m k xz` is `a` to `g`, `m`, `k`, and `x` to `z`. The selection lights up as you type.
  `Enter` marks it; `/ag:rm` runs a verb on it.
- **`:` or a space starts a verb.** After a selection only `:` does (a space parts labels).

### Labels

Entries are lettered in list order, alphabetical unless sorted otherwise. Up to 26 entries: `a` to `z`. With more, every
label is a letter and a number: `a1`…`a9`, `b1`…`b9`, …; over 234 entries, `a01`…`a99`, `b01`…

A token is one label, or two written together for a range with both ends: `ag`, `a3b2`. A label starts at a letter and
takes the digits after it, so there is one way to read it. With numbered labels a letter alone is all its entries: `b`
is `b1`…`b9`, `ac` is `a1` to the end of `c`, `a5b` is `a5` to the end of `b`.

- A filter keeps the labels (an entry keeps its letter) and a range skips what is filtered out.
- A token that names nothing shown, or a range written backwards, is an error, and then nothing runs.

## Marks

What is lit is what a verb takes: the marked entries and those named on the line; with none, the highlighted one.
Marks stay while you move between directories, so mark here, go there, `:cp .`. The header counts them, and says how
many are not in view. `:marks` lists them all. After a copy, move, trash or rm the entries done are unmarked.

Going somewhere (`Enter` on an empty or filter line, `focus`) follows the highlight and ignores marks.

## Keys

| Key | |
| --- | --- |
| `Enter` | enter the directory, open the file, or run the line |
| `alt-Enter` | quit into the highlighted directory; on a file, open it and quit |
| `Esc` | one step back: the line's last part (verb, labels, filter), the marks list, the marks in view, the directory before, the other marks. Never quits |
| `Up` `Down`, `alt-i` `alt-k` | move; `PageUp` `PageDown`; `ctrl-Home` `ctrl-End` |
| `Left` `Right` | on an empty line: parent, enter. Else move in the line |
| `alt-j` `alt-l` | parent, enter |
| `Tab` | in a verb: complete the verb or path. Else mark and go down (`shift-Tab`: up) |
| `ctrl-g`, `Insert` | mark or unmark the highlighted entry |
| `ctrl-a` | mark everything shown |
| `ctrl-e` | edit in `$EDITOR` |
| `F2` | rename |
| `ctrl-t` | a shell here |
| `F5` | read the directory again |
| `?` (empty line), `F1` | keys and verbs |
| `ctrl-q`, `ctrl-c` | quit |
| `Home` `End`, `ctrl-Left` `ctrl-Right` | in the line: ends, words |
| `ctrl-w`, `ctrl-Backspace` / `ctrl-u` / `ctrl-k` | delete a word / to the start / to the end |

The mouse: click to highlight, click again to enter or open, click a label to mark, wheel to move.

## Verbs

A verb is typed by its name, its shortcut, or a start of the name only one verb has (not for `rm` and `trash`).

| Verb | |
| --- | --- |
| `open` (`o`), `edit` (`e`) | the system's program (`opener`); `$EDITOR` with all the selection |
| `focus [path]` (`f`), `parent` (`p`), `back` (`b`) | move about |
| `cd [path]` | quit, the shell going to the directory shown (or the path) |
| `create {path}` (`c`), `touch {path}`, `mkdir {path}` (`md`) | a new file and edit it; an empty file; a directory |
| `rename {name}` | within the directory, one entry |
| `move {to}` (`mv`), `copy {to}` (`cp`) | into a directory (`new/` makes it), or one entry under a new name. `to` starts from the directory shown |
| `trash`, `rm` | to the trash; for good, after a question |
| `mark` (`m`, `stage`), `unmark` (`u`, `unstage`), `toggle`, `all`, `clear` (`cls`), `marks` | marks |
| `sort_by_name` (`sn`), `sort_by_date` (`sd`), `sort_by_size` (`ss`), `sort_by_type` (`st`), `invert` (`i`) | order |
| `refresh`, `print_path` (`pp`), `help` (`?`), `quit` (`q`), `terminal` | |

## Your own verbs

`~/.config/desk/files.toml` (`--conf` for another); `/usr/share/desk-files/files.toml` is an example with every key and
placeholder. The names are broot's, so a `verbs.hjson` entry carries over:

```toml
[[verbs]]
invocation = "zip {name}"
external = ["zip", "-r", "{name}.zip", "{file-root-relative:space-separated}"]
leave_broot = false
```

A command runs without a shell: never put a placeholder inside a script given to `sh -c`; pass it as an argument. A
file's name alone (`{file-name}`, `{file-stem}`) can start with `-`: put `--` before it (`{file-root-relative}` gets
`./` then).

## Where it differs from broot

- One level, no tree; hidden and ignored files are always there.
- A filter matches names only; there are no `/regex` or content searches (`/` selects).
- `Esc` does one thing at a time. `+` and `-` are typed, not stage keys.
- `create`, `mkdir`, `cp` and `mv` start from the directory shown, not from the highlighted entry.
- `rm`, `cp`, `mv`, `mkdir`, `rename` are built in, not `rm -rf`, `cp -r`, `mv`: nothing is overwritten, and `rm` asks.
- A directory has no size (sorting by size puts directories after the files).

## Limits

- The list is read when you arrive and after your own actions; `F5` shows what others changed.
- While a copy or move runs the screen waits; `Esc` stops it (a half-made copy is removed; what was done stays done).
  Deleting one big directory cannot be stopped midway.
- A move to another file system copies: hard links, owners and extended attributes are not kept.
- In a terminal without the kitty keyboard protocol, `Esc` followed at once by a key can be read as `alt`-that-key, and
  in tmux set `escape-time` low.
