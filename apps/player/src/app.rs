use crate::{
    backend::{self, Backend},
    config::{Config, Keys},
    covers::Covers,
    library::Album,
    pages::{Env, albums, help, now_playing, options},
    playbar,
    player::Track,
    state::{self, State},
    view::{Focus, View},
};
use deskkit::layout::{self, Sides};

/// The application: the player connection, the two pages, the options pane and everything the keys and the layout
/// depend on (the focus, the view, the keybinds).
pub struct App {
    pub(crate) backend: Backend,
    covers: Covers,
    /// Split (both pages) or single (the focused page alone); remembered between runs.
    pub(crate) view: View,
    /// The page the keys act on, always one of the two; the focus keys or the pointer moving over a page switch it, and in the
    /// single view it is the page shown. Whether it has a highlighted item is the page's own (`Prompt::item`).
    pub(crate) focus: Focus,
    /// This frame typed a space. A layout switch on Space (Super+Space, say) presses the key but types nothing.
    pub(crate) spaced: bool,
    /// The window was wider than tall when last drawn: the pages sit side by side.
    pub(crate) wide: bool,
    /// Where the two pages were drawn in the split view: the pointer and the focus keys go by it.
    pub(crate) regions: deskkit::focus::Regions<Focus>,
    pub(crate) albums: albums::State,
    pub(crate) np: now_playing::State,
    /// The options of an item, open: they take the place of Now playing.
    pub(crate) options: Option<mpdgrid_core::options::Options>,
    pub(crate) keys: Keys,
    /// The keybinds list is open: it takes Now playing's place, like the options.
    pub(crate) help: bool,
    playbar: playbar::State,
    now_playing_scale: f32,
    /// The pointer focuses the panel and highlights the item it moves over (config).
    pub(crate) mouse_focus: bool,
    /// The sides Now playing takes in the split view (config).
    pub(crate) sides: Sides,
    /// What is saved between runs: the view, and the last scale when the config sets none.
    state: State,
    remember_zoom: bool,
    zoom: f32,
    /// Wheel and touchpad scrolling that feels like the platform's.
    scrolling: fastframe_scroll::Scrolling,
}

impl App {
    /// Builds the app from the config and the saved state. `zoom` is the UI scale the window already uses.
    pub fn new(backend: Backend, cfg: &Config, state: State, zoom: f32, ctx: egui::Context) -> Self {
        Self {
            backend,
            covers: Covers::new(backend::art(cfg), ctx),
            view: state.view.unwrap_or(View::Split),
            focus: Focus::Albums,
            spaced: false,
            wide: true,
            regions: Default::default(),
            albums: Default::default(),
            np: Default::default(),
            options: None,
            keys: cfg.keys.clone(),
            help: false,
            playbar: Default::default(),
            now_playing_scale: cfg.now_playing_scale,
            mouse_focus: cfg.mouse_focus,
            sides: Sides { right: cfg.now_playing_right, bottom: cfg.now_playing_bottom },
            state,
            remember_zoom: cfg.ui_scale.is_none(),
            zoom,
            scrolling: Default::default(),
        }
    }

    /// Carries out what was chosen in the open options and closes them.
    pub(crate) fn run_option(&mut self, action: mpdgrid_core::options::Action, albums: &[Album]) {
        if let Some(options) = self.options.take() {
            action.run(&options.target, albums, &self.backend);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        deskkit::input::drop_tab(raw);
    }

    /// One frame: read the player, move the focus, handle the keys, draw the playbar and the pages, then act on what
    /// the options chose.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // First thing in the frame, before any scroll area reads the input.
        self.scrolling.apply(ui.ctx());
        self.remember_zoom(ui.ctx());

        let (albums, queue, status, error, playlists) = {
            let s = self.backend.shared.lock().unwrap();
            (s.albums.clone(), s.queue.clone(), s.status.clone(), s.error.clone(), s.playlists.clone())
        };
        let playing = status.as_ref().and_then(|s| s.song);
        let current = playing.and_then(|p| queue.get(p));
        let two_pages = current.is_some();
        // Without a song there is only the album grid.
        if !two_pages {
            self.focus = Focus::Albums;
        }

        let env = Env {
            pointed: self.pointed(ui),
            albums: &albums,
            queue: &queue,
            playlists: &playlists,
            playing,
            elapsed: status.as_ref().map_or_else(Default::default, |s| s.elapsed),
            np_scale: self.now_playing_scale,
        };
        // Keys first, so that what they change is drawn in this same frame.
        self.input(ui, &env, two_pages);
        let focus = if two_pages { self.focus } else { Focus::Albums };
        // Panels first, so the page gets what is left. The playbar's top edge is its progress line.
        if let (Some(song), Some(status)) = (current, &status) {
            let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::ZERO);
            egui::Panel::bottom("playbar").frame(frame).show_separator_line(false).show(ui, |ui| {
                if playbar::show(ui, &mut self.playbar, status, song, &self.backend) {
                    self.focus = self.focus.toggled();
                }
            });
        }
        // Remember the view for the next start.
        if self.state.view != Some(self.view) {
            self.state.view = Some(self.view);
            state::save(&self.state);
        }

        let chosen = self.pages(ui, &env, current, focus, error.as_deref());

        // Playing an album replaced the queue, which is therefore in number order again.
        if std::mem::take(&mut self.albums.played) {
            self.np.reset_sort();
        }
        // A click on an option; a page that was asked for options says which item they are for.
        if let Some(action) = chosen {
            self.run_option(action, &albums);
        }
        if let Some(target) = self.albums.prompt.take_target().or_else(|| self.np.prompt.take_target()) {
            self.options = Some(mpdgrid_core::options::Options::new(target));
            ui.ctx().request_repaint();
        }
    }
}

impl App {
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

    /// The page or pages: both side by side, or the one with the focus; the options and the keybinds take Now playing's
    /// place, or the whole window in the single view. Returns what a click on an option chose.
    fn pages(
        &mut self,
        ui: &mut egui::Ui,
        env: &Env,
        current: Option<&Track>,
        focus: Focus,
        error: Option<&str>,
    ) -> Option<mpdgrid_core::options::Action> {
        let space = ui.available_size();
        self.wide = space.x > space.y;
        // What can be drawn, each as a closure over what it needs, so the layouts below only say what goes where.
        let backend = &self.backend;
        let (help, keys) = (self.help, &self.keys);
        // What takes Now playing's place while open.
        let pane_open = help || self.options.is_some();
        let pane = |ui: &mut egui::Ui, o: &mut Option<mpdgrid_core::options::Options>, covers: &mut Covers| match o {
            _ if help => {
                help::show(ui, keys, env.np_scale);
                None
            }
            Some(o) => options::show(ui, o, env, covers),
            None => None,
        };
        let now_playing = |ui: &mut egui::Ui, st: &mut now_playing::State, covers: &mut Covers, song: &Track| {
            now_playing::show(ui, st, st.prompt.item && focus == Focus::NowPlaying, env, song, covers, backend)
        };
        let grid = |ui: &mut egui::Ui, st: &mut albums::State, covers: &mut Covers| {
            if let Some(e) = error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            albums::show(ui, st, st.prompt.item && focus == Focus::Albums, env, covers, backend)
        };
        let mut chosen = None;
        let playbar = current.is_some();
        let (page, grid_page) = (layout::page(ui.style(), playbar), layout::grid(ui.style(), playbar));
        match (self.view, current) {
            // Both pages: Now playing (or the pane in its place) in a panel, the albums in the rest.
            (View::Split, Some(song)) => {
                let (panel, frame) = layout::side_panel(ui.style(), ui.available_size(), self.sides, help);
                let pane_side = panel.frame(frame).show(ui, |ui| {
                    if pane_open {
                        chosen = pane(ui, &mut self.options, &mut self.covers);
                    } else {
                        now_playing(ui, &mut self.np, &mut self.covers, song);
                    }
                });
                let rest = egui::CentralPanel::default()
                    .frame(grid_page)
                    .show(ui, |ui| grid(ui, &mut self.albums, &mut self.covers));
                self.regions.clear();
                self.regions.add(Focus::NowPlaying, deskkit::focus::area(pane_side.response.rect));
                self.regions.add(Focus::Albums, deskkit::focus::area(rest.response.rect));
                self.focus_under_pointer(ui, env.pointed);
            }
            // Otherwise one thing fills the window: the pane,
            _ if pane_open => {
                egui::CentralPanel::default()
                    .frame(page)
                    .show(ui, |ui| chosen = pane(ui, &mut self.options, &mut self.covers));
            }
            // Now playing,
            (View::Single, Some(song)) if focus == Focus::NowPlaying => {
                egui::CentralPanel::default()
                    .frame(page)
                    .show(ui, |ui| now_playing(ui, &mut self.np, &mut self.covers, song));
            }
            // or the albums.
            _ => {
                egui::CentralPanel::default()
                    .frame(grid_page)
                    .show(ui, |ui| grid(ui, &mut self.albums, &mut self.covers));
            }
        }
        chosen
    }
}
