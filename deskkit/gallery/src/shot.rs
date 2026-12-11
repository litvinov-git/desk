//! Headless screenshots: a specimen rendered to a PNG without a window or a compositor.

use crate::specimens::{self, State};
use deskkit::theme::{Theme, install};
use egui_kittest::Harness;
use std::path::Path;

/// Renders the specimen `name` at `size` points and `scale` pixels per point to `out`, with the theme in `theme`.
pub fn render(name: &str, out: &Path, size: (f32, f32), scale: f32, theme: &Theme) -> Result<(), String> {
    if name == "window" {
        return render_window(out, size, scale, theme);
    }
    let specimen = specimens::find(name).ok_or_else(|| {
        let names: Vec<_> = specimens::ALL.iter().map(|s| s.name).collect();
        format!("no specimen `{name}`; there are: {}", names.join(", "))
    })?;
    let mut state = State::default();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(scale)
        .wgpu()
        .with_accessibility_check(false)
        .build_ui(|ui| {
            egui::CentralPanel::default().show(ui, |ui| (specimen.show)(ui, &mut state, &Default::default()));
        });
    install(&harness.ctx, theme);
    harness.run();
    let image = harness.render()?;
    image.save(out).map_err(|e| format!("{}: {e}", out.display()))
}

/// The whole window (the sidebar and the first specimen) rendered the same way; the name `window`.
fn render_window(out: &Path, size: (f32, f32), scale: f32, theme: &Theme) -> Result<(), String> {
    let mut gallery = crate::Gallery::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(scale)
        .wgpu()
        .with_accessibility_check(false)
        .build_ui(|ui| gallery.draw(ui));
    install(&harness.ctx, theme);
    harness.run();
    let image = harness.render()?;
    image.save(out).map_err(|e| format!("{}: {e}", out.display()))
}
