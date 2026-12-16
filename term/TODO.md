# term

- Rex client at the compositor level, on `term-core`. No public specification of the server protocol was found
  (2026-12-16); only OSC 7501 and 7577 are published.
- before the compositor hosts `term-core`: find fonts off the drawing thread
- start the server with the session and open terminals through `desk-term --client`
- selection, clipboard, bracketed paste
- mouse reporting; the wheel as arrows on the alternate screen; focus reports
- synchronized output (mode 2026), so full-screen programs do not tear
- cursor blink, IME, kitty graphics
- curly, double, dotted and dashed underlines (drawn single now), underline colour
- box drawing and blocks drawn by us, not by the font
- colours and font from the desktop's theme
