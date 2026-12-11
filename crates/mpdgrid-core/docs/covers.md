# `crates/core/src/covers.rs`

Album covers, loaded in the background so scrolling never waits for the disk or the network.

## Pipeline
`Loader::request(cover, size)` queues a job unless it is already on its way; `Loader::finished()` returns the pictures that
are done (`image::RgbaImage`, or `None` for a failure). The UI crate keeps the textures: egui's `Covers::get(ctx, cover,
size)` returns the texture if it is loaded, otherwise requests it and returns `None` (the page draws a placeholder).
Four worker threads (`WORKERS`) take jobs **last-in first-out**, so what just scrolled into view loads
first. A job (`load`):
1. the thumbnail on disk (`~/.cache/mpdgrid/covers/<hash>.jpg`), else
2. the source: an image file in the album folder (`library::find_cover`), else the track's embedded art, which the backend
   supplies (`Art`); decoded and downscaled to `size`, then written to the disk cache
   (write to a temporary name, then rename).

Finished images come back over a channel and the UI turns them into textures on its own thread; each worker calls the
`wake` it was given (egui: `request_repaint`).

## Details
- `Cover { file, track, stamp }`: the image file if any, the MPD path of a track of the album, and that track's last-modified
  time (so replaced art is noticed).
- The cache key is a hash of the track, the stamp, the size and the image file's path and modification time. It is not
  stable across Rust versions, which only costs a one-time cache miss.
- Thumbnail sizes come in 128 px steps (256 to 1024), chosen by the page from the on-screen size and the zoom.
- `file(cover, art)` gives the cover as an image file, for the media controls.
- MPD allows 10 connections by default, hence only 4 workers (plus the backend's).
