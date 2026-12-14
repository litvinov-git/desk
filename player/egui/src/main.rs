//! mpdgrid: an album-focused MPD frontend (egui + FastFrame). See `CLAUDE.md` and `docs/` for how it fits together.

use mpdgrid::{
    Player, backend, cli,
    config::Config,
    state::{self, State},
};

/// The window: the player, and what only a window of its own keeps and remembers.
struct Window {
    player: Player,
    /// What is saved between runs: the view, and the last scale when the config sets none.
    state: State,
    remember_zoom: bool,
    zoom: f32,
    /// Wheel and touchpad scrolling that feels like the platform's.
    scrolling: fastframe_scroll::Scrolling,
}

impl Window {
    fn new(cc: &eframe::CreationContext, cfg: &Config) -> Self {
        deskkit::file::install_watched(&cc.egui_ctx);
        let state = state::load();
        // Configured scale wins; otherwise the last one used (and keep remembering it).
        let zoom = cfg.ui_scale.or(state.ui_scale).unwrap_or(1.0).clamp(0.5, 4.0);
        cc.egui_ctx.set_zoom_factor(zoom);
        let ctx = cc.egui_ctx.clone();
        let backend = backend::Backend::spawn(cfg.clone(), move || ctx.request_repaint());
        Self {
            player: Player::new(backend, cfg, state.view, cc.egui_ctx.clone()),
            state,
            remember_zoom: cfg.ui_scale.is_none(),
            zoom,
            scrolling: Default::default(),
        }
    }

    /// Ctrl +/- changes egui's zoom factor; remember it for the next start unless the config sets one.
    fn remember_zoom(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        if (zoom - self.zoom).abs() > 1e-3 {
            self.zoom = zoom;
            if self.remember_zoom {
                self.state.ui_scale = Some(zoom);
                state::save(&self.state);
            }
        }
    }
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        deskkit::input::drop_tab(raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // First thing in the frame, before any scroll area reads the input.
        self.scrolling.apply(ui.ctx());
        self.remember_zoom(ui.ctx());
        self.player.frame(ui);
        // Remember the view for the next start.
        if self.state.view != Some(self.player.view()) {
            self.state.view = Some(self.player.view());
            state::save(&self.state);
        }
    }
}

/// Reads the command line and the config, then opens the window.
fn main() -> eframe::Result {
    let cfg = cli::config_or_exit();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("mpdgrid").with_inner_size([1100.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native("mpdgrid", options, Box::new(|cc| Ok(Box::new(Window::new(cc, &cfg)))))
}
