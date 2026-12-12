# `deskkit/ui/src/raster.rs`

egui's meshes painted on the CPU into an `Xrgb8888` buffer, for the screens that must not depend on a GPU (the lock
screen, the grant prompt, the screenshot overlay). `Raster::update(textures_delta)` for every pass, then
`paint(canvas, size, scale, background, primitives)`, or `draw(canvas, size, scale, primitives)` over what the canvas
already holds (a picture). `shade(canvas, color)` blends a colour over a whole buffer.
