# `deskkit/ui/src/image.rs`

A picture for a tile or a cover, whatever the app has: `Picture::Texture(&TextureHandle)` (album covers), `Picture::Source(ImageSource)`
(anything egui loads: an icon from bytes or a file), `Picture::Icon(Option<&TextureHandle>, side)` (an icon of that side in
the middle of the box with nothing behind it, and nothing without one: the hub's app tiles) or `Picture::Blank` (an empty placeholder until it
exists). `From<&TextureHandle>` and `From<Option<&TextureHandle>>` exist, so `texture.as_ref().into()` works.

- `show(ui, picture, size, sense) -> Response`: draws it in a box of `size`, keeping the aspect ratio.
