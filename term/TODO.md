# term

- Rex client at the compositor level, on `term-core`. No public specification of the server protocol was found
  (2026-12-16); only OSC 7501 and 7577 are published.
- before the compositor hosts `term-core`: find fonts off the drawing thread
- selection, clipboard (Ctrl+Shift+C/V, middle click, OSC 52 from programs), bracketed paste
- mouse reporting of clicks and motion (the wheel is done); focus reports
- Shift+PageUp/PageDown through the history, search in it, a sign of how far back the view is
- font zoom (Ctrl with +, - and 0)
- clickable links
- a new window in the current directory
- ask before closing a window with a running program
- the text pointer over the window; the bell
- synchronized output (mode 2026), so full-screen programs do not tear
- cursor blink, IME, kitty graphics
- curly, double, dotted and dashed underlines (drawn single now), underline colour
- box drawing and blocks drawn by us, not by the font
- colours and font from the desktop's theme
