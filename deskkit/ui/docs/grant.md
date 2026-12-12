# `deskkit/ui/src/grant.rs`

The grant prompt's look, used by `desk-prompt` (`compositor/prompt/`) and the gallery; ported from the draft
`grant-prompt`. `draw(painter, screen, &Content, palette)`: "Allow access?", rows of label and value (values wrap), the
password field, the keyboard layout, Caps Lock, the error and the key hint, centred on the screen. The strings come
ready to show: whoever fills them escapes what a process said about itself.
