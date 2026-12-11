# `crates/deskkit/src/image.rs`

A picture for a tile or a cover, whatever the app has: `Picture::Texture(&TextureHandle)` (album covers), `Picture::Source(ImageSource)`
(anything egui loads: an icon from bytes or a file, a launcher's app icon) or `Picture::Blank` (an empty placeholder until it
exists). `From<&TextureHandle>` and `From<Option<&TextureHandle>>` exist, so `texture.as_ref().into()` works.

- `show(ui, picture, size, sense) -> Response`: draws it in a box of `size`, keeping the aspect ratio.
