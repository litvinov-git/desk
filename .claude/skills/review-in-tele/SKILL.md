---
name: review-in-tele
description: Open the code Claude just wrote or changed in a new terminal window on the user's desktop, in the editor `tele`, at the exact lines, for review. Use when the user asks to open, show or look at the logic that was written, "in another term", "in tele", or for review.
---

# Review changed code in tele

`tele` is the user's editor (a helix build, `/usr/local/bin/tele`). It takes `file:line` arguments and opens
each file at that line. `desk-term [command args…]` runs a command in a new window of the desk terminal.

1. Find the places: `git diff -U0` (and `git status` for new files); take the first changed line of each hunk
   that holds the logic (not formatting, not tests unless they are the point). Use absolute paths.
2. Open it from the shell, in the background, so the call returns: `nohup desk-term tele /abs/a.rs:103 /abs/b.rs:136
   >/dev/null 2>&1 &` (the shell has the compositor's Wayland environment). This is an ordinary program start, not
   desktop control, so it needs no `cctl` grant; `cctl spawn` is not needed. Check with `pgrep -a tele`.
3. Do not focus, move or type into windows (that is the `desktop` skill's, with its grants). Say a new window opened.
4. Tell the user in one line what each file:line holds, so they know where to look.

Do not edit while they review; wait for their comments.
