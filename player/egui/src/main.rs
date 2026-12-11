//! mpdgrid: an album-focused MPD frontend (egui + FastFrame). See `CLAUDE.md` and `docs/` for how it fits together.

mod app;
mod covers;
mod input;
mod pages;
mod playbar;

// The toolkit-neutral half, under the names the modules here use.
use mpdgrid_core::{backend, cli, config, library, player, state, view};

/// Reads the command line and the config, then opens the window.
fn main() -> eframe::Result {
    let cfg = cli::config_or_exit();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("mpdgrid").with_inner_size([1100.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "mpdgrid",
        options,
        Box::new(|cc| {
            deskkit::file::install_watched(&cc.egui_ctx);
            let saved = state::load();
            // Configured scale wins; otherwise the last one used (and keep remembering it).
            let scale = cfg.ui_scale.or(saved.ui_scale).unwrap_or(1.0).clamp(0.5, 4.0);
            cc.egui_ctx.set_zoom_factor(scale);
            let app = app::App::new(
                {
                    let ctx = cc.egui_ctx.clone();
                    backend::Backend::spawn(cfg.clone(), move || ctx.request_repaint())
                },
                &cfg,
                saved,
                scale,
                cc.egui_ctx.clone(),
            );
            Ok(Box::new(app))
        }),
    )
}
