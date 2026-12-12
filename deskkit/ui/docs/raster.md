# `deskkit/ui/src/raster.rs`

egui's meshes painted on the CPU into an `Xrgb8888` buffer, for the screens that must not depend on a GPU (the lock
screen, the grant prompt). `Raster::update(textures_delta)` for every pass, then
`paint(canvas, size, scale, background, primitives)`.
