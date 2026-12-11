//! The tweak panel: sliders and pickers for the theme, applied as they move. "Save" writes the shared theme file, which
//! every app that watches it picks up.

use deskkit::{
    file,
    theme::{Theme, apply},
};
use egui::Ui;

/// The panel's state: the theme being edited and the last message.
pub struct Tweak {
    /// The theme as edited.
    pub theme: Theme,
    /// What the last save or load said.
    message: String,
}

impl Tweak {
    /// Starts from the shared theme file, or the desk theme.
    pub fn new() -> Self {
        let theme = file::default_path().and_then(|p| file::load(&p).ok()).unwrap_or_default();
        Self { theme, message: String::new() }
    }

    /// Draws the panel and applies the theme when anything changed.
    pub fn show(&mut self, ui: &mut Ui) {
        let before = self.theme.clone();
        let p = &mut self.theme.palette;
        ui.strong("Palette");
        for (name, color) in [
            ("window", &mut p.window),
            ("panel", &mut p.panel),
            ("surface", &mut p.surface),
            ("surface hover", &mut p.surface_hover),
            ("surface active", &mut p.surface_active),
            ("outline", &mut p.outline),
            ("text", &mut p.text),
            ("secondary", &mut p.secondary),
            ("accent", &mut p.accent),
            ("accent hover", &mut p.accent_hover),
            ("on accent", &mut p.on_accent),
        ] {
            ui.horizontal(|ui| {
                ui.color_edit_button_srgba(color);
                ui.label(name);
            });
        }
        ui.add_space(8.0);
        ui.strong("Shape and metrics");
        let m = &mut self.theme.metrics;
        ui.add(egui::Slider::new(&mut self.theme.radius, 0.0..=16.0).text("radius"));
        ui.add(egui::Slider::new(&mut m.line_h, 16.0..=48.0).text("guide line"));
        ui.add(egui::Slider::new(&mut m.gap, 0.0..=48.0).text("guide gap"));
        ui.add(egui::Slider::new(&mut m.row, 1.2..=3.0).text("row height"));
        ui.add(egui::Slider::new(&mut m.title, 1.0..=2.0).text("title size"));
        if self.theme != before {
            apply(ui.ctx(), &self.theme);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                self.message = match file::default_path() {
                    Some(path) => {
                        file::save(&path, &self.theme).map_or_else(|e| e, |()| format!("saved {}", path.display()))
                    }
                    None => "no config folder".into(),
                };
            }
            if ui.button("Reset").clicked() {
                self.theme = Theme::desk();
                apply(ui.ctx(), &self.theme);
            }
        });
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
    }
}
