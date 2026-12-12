# lock

The lock screen's picture: `lock::draw(painter, screen, &Content, &Palette)`. The time and date in the middle, the
`password` field under them, then the keyboard layout (left), Caps Lock (centre) and the battery (right), and the last
error. It only paints: `desk-lock` fills `Content`, holds the typed password and decides when to unlock. Used by
`desk-lock` and the gallery specimen `lock screen`.
