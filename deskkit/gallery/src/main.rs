//! gallery: the desktop's components on fake data, to draft and style them without building an app. It is navigated with
//! the same keys as the player (`deskkit_core::keys::Keymap`): the motion keys move the highlight, Shift + a motion key
//! moves the focus between the sidebar and the page, `f` searches, `s` sorts, `v` switches between split and single,
//! `;` opens the theme tweak panel, `?` lists the keys.
//!
//! ```text
//! gallery                                  the window
//! gallery --list                           the specimens' names
//! gallery --shot NAME OUT.png [--scale S] [--size WxH] [--theme FILE]
//!                                          one specimen (or `window`, the whole window) as a PNG, headless (OUT is an
//!                                          absolute path)
//! ```

mod fake;
mod shot;
mod specimens;
mod tweak;

use deskkit::{
    focus::{self, Regions},
    input as keyboard, items,
    prompt::{INVERT, Out, Prompt},
    routing::{self, Command},
    theme::Theme,
    widgets::{entry, list},
};
use deskkit_core::{keys::Keymap, nav::Nav};
use egui::{Event, Key};
use specimens::{Ctx, State};
use std::path::PathBuf;

/// The widths of the matrix's columns, in points: a narrow side panel, a normal one, a full page.
const WIDTHS: [f32; 3] = [320.0, 560.0, 900.0];

/// The two regions that can have the focus.
#[derive(Clone, Copy, PartialEq)]
enum Region {
    /// The list of specimens.
    Side,
    /// The specimen shown.
    Page,
}

/// The window's state.
struct Gallery {
    /// The specimen shown.
    selected: usize,
    /// Fake state the specimens share.
    state: State,
    /// The sidebar's prompt: search and sort over the specimens' names.
    side: Prompt,
    /// Alphabetical, not in the order they are written; and inverted.
    alphabetical: bool,
    inverted: bool,
    /// The region the keys act on.
    focus: Region,
    /// Where the regions were drawn, for the focus keys and the pointer.
    regions: Regions<Region>,
    /// One region at a time (the focused one), not both.
    single: bool,
    /// The keybinds list is open, in place of the page.
    help: bool,
    keys: Keymap,
    /// The tweak panel.
    tweak: tweak::Tweak,
    tweaking: bool,
    /// Whether the specimen is shown at three widths side by side.
    matrix: bool,
}

impl Gallery {
    fn new() -> Self {
        Self {
            selected: 0,
            state: State::default(),
            side: Prompt::lit(),
            alphabetical: false,
            inverted: false,
            focus: Region::Page,
            regions: Regions::default(),
            single: false,
            help: false,
            keys: Keymap::default(),
            tweak: tweak::Tweak::new(),
            tweaking: false,
            matrix: false,
        }
    }

    /// The prompt of the region that has the keys: the sidebar's, or the shown specimen's if it has one.
    fn prompt(&mut self) -> Option<&mut Prompt> {
        match self.focus {
            Region::Side => Some(&mut self.side),
            Region::Page => specimens::ALL[self.selected].keys.map(|k| (k.prompt)(&mut self.state)),
        }
    }

    /// A sort letter of the sidebar: alphabetical, written order, invert.
    fn sort_side(&mut self, letter: char) {
        match letter {
            'a' => (self.alphabetical, self.inverted) = (true, false),
            'o' => (self.alphabetical, self.inverted) = (false, false),
            INVERT => self.inverted = !self.inverted,
            _ => return,
        }
        self.side.done_sorting();
    }

    /// The specimens in the sidebar: indices into `ALL`, the matches of a search or the sorted order.
    fn side_order(&self) -> Vec<usize> {
        let names = specimens::ALL.iter().map(|s| s.name);
        if let Some(found) = self.side.matches(names) {
            return found;
        }
        let mut order: Vec<usize> = (0..specimens::ALL.len()).collect();
        if self.alphabetical {
            order.sort_by_key(|&i| specimens::ALL[i].name);
        }
        if self.inverted {
            order.reverse();
        }
        order
    }

    /// One key event: the keybinds list takes the keyboard when open; otherwise `deskkit::routing` says what it asks
    /// for: to move, switch the view, open the tweak panel, move the focus or go to the region's search and sort.
    fn on_event(&mut self, event: &Event) {
        let keys = self.keys.clone();
        if self.help {
            self.help &= !routing::closes_help(&keys, event);
            return;
        }
        match routing::command(&keys, event, self.prompt().map(|p| &*p)) {
            Command::Move(nav) => {
                let Some(prompt) = self.prompt() else { return };
                // A move key brings a highlight back first; Enter then only does that.
                if !(prompt.bring_back() && nav == Nav::Enter) {
                    prompt.go(nav);
                }
            }
            Command::View => self.single = !self.single,
            Command::Help => self.help = true,
            Command::Options => self.tweaking = !self.tweaking,
            Command::Focus(way) => {
                // Side by side any direction finds the neighbour; with one region shown it leads to the other.
                let other = if self.focus == Region::Side { Region::Page } else { Region::Side };
                let found = self.regions.towards(self.focus, way);
                if let Some(to) = found.or(self.single.then_some(other)) {
                    self.focus = to;
                }
            }
            Command::Leave if self.tweaking => self.tweaking = false,
            Command::Leave => {
                if let Some(prompt) = self.prompt() {
                    prompt.item = false;
                }
            }
            Command::Other => self.page_event(event, &keys),
        }
    }

    /// An event for the focused region's prompt: its search and sort keys.
    fn page_event(&mut self, event: &Event, keys: &Keymap) {
        let Some(out) = self.prompt().map(|p| p.handle(event, keys)) else { return };
        if let Out::Sort(letter) = out {
            match self.focus {
                Region::Side => self.sort_side(letter),
                Region::Page => (specimens::ALL[self.selected].keys.expect("a prompt").sort)(&mut self.state, letter),
            }
        }
        // The search needs a highlight: Enter takes it.
        if let Some(prompt) = self.prompt()
            && prompt.takes_text()
        {
            prompt.item = true;
        }
    }

    /// The sidebar: the specimens as rows, with the search and sort controls above.
    fn sidebar(&mut self, ui: &mut egui::Ui, pointed: bool) {
        let focused = self.focus == Region::Side && self.side.item;
        let sorts = [entry("a", "alphabetical", self.alphabetical), entry("o", "original", !self.alphabetical)];
        let sorts: Vec<_> = sorts.into_iter().chain([entry("i", "invert", self.inverted)]).collect();
        if let Some(letter) = self.side.controls(ui, "side", &sorts, focused) {
            self.sort_side(letter);
        }
        let order = self.side_order();
        let size = egui::TextStyle::Body.resolve(ui.style()).size;
        let selected = self.selected;
        let picked = items::list(ui, &mut self.side, focused, pointed, order.len(), size, |ui, i, lit| {
            let index = order[i];
            let fill = if index == selected {
                Some(ui.visuals().widgets.active.bg_fill)
            } else {
                lit.then(|| ui.visuals().widgets.hovered.bg_fill)
            };
            let name = (specimens::ALL[index].name, deskkit::widgets::soft(ui));
            deskkit::widgets::row(ui, size, ("", 0.0), name, 0.0, fill).0
        });
        if let Some(index) = picked.and_then(|i| order.get(i)) {
            self.selected = *index;
            // A search closes when something is picked, like playing an item in the player.
            self.side.close_after_play();
            self.focus = Region::Page;
        }
    }

    /// The page: the keybinds when open, otherwise the specimen (or three of it side by side).
    fn page(&mut self, ui: &mut egui::Ui, pointed: bool) {
        if self.help {
            let k = &self.keys;
            let motion = k.motion_label();
            let rows = [
                (k.search.label(), "Search the list or the grid"),
                (k.sort.label(), "Sort it"),
                (k.options.label(), "Theme tweak panel"),
                (k.view.label(), "Switch the view (split / single)"),
                (k.help.label(), "Show or close this list"),
                (motion.clone(), "Move: up, left, down, right"),
                (format!("Shift + {motion}"), "Focus the region that way"),
                ("Enter".into(), "Pick the highlighted"),
                ("Esc".into(), "Close, then clear the highlight"),
                ("Ctrl +".into(), "Zoom in"),
                ("Ctrl -".into(), "Zoom out"),
            ];
            let pairs: Vec<_> = rows.iter().map(|(a, b)| (a.clone(), b.to_string())).collect();
            list(ui, &pairs, egui::TextStyle::Body.resolve(ui.style()).size, true);
            return;
        }
        let specimen = &specimens::ALL[self.selected];
        let focused = self.focus == Region::Page && specimen.keys.is_some_and(|k| (k.prompt)(&mut self.state).item);
        let cx = Ctx { focused, pointed };
        if !self.matrix {
            (specimen.show)(ui, &mut self.state, &cx);
            return;
        }
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for width in WIDTHS {
                    ui.allocate_ui(egui::vec2(width, ui.available_height()), |ui| {
                        ui.set_width(width);
                        ui.weak(format!("{width} pt"));
                        (specimen.show)(ui, &mut self.state, &cx);
                    });
                    ui.separator();
                }
            });
        });
    }
}

impl eframe::App for Gallery {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        keyboard::drop_tab(raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl Gallery {
    /// One frame: the keys, then the sidebar and the page (or one of them), then the pointer's focus.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let pointed =
            ui.input(|i| i.events.iter().any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. })));
        let events = ui.input(|i| i.events.clone());
        for event in &events {
            self.on_event(event);
        }
        // Plain arrows are the keys' (move), not egui's (focus between widgets), unless a field is being typed in.
        let typing = self.prompt().is_some_and(|p| p.takes_text());
        let ours = |e: &Event| matches!(e, Event::Key { key: Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight, modifiers, .. } if modifiers.is_none() && !typing);
        ui.input_mut(|i| i.events.retain(|e| !ours(e)));

        self.regions.clear();
        let show_side = !self.single || self.focus == Region::Side;
        let show_page = !self.single || self.focus == Region::Page;
        if self.tweaking {
            egui::Panel::right("tweak").show(ui, |ui| self.tweak.show(ui));
        }
        if show_side {
            let panel = egui::Panel::left("specimens").resizable(false);
            let panel = if self.single { panel.exact_size(ui.available_width()) } else { panel };
            let shown = panel.show(ui, |ui| {
                self.sidebar(ui, pointed);
                ui.add_space(8.0);
                ui.checkbox(&mut self.matrix, "three widths");
            });
            self.regions.add(Region::Side, focus::area(shown.response.rect));
        }
        if show_page {
            let shown = egui::CentralPanel::default().show(ui, |ui| self.page(ui, pointed));
            self.regions.add(Region::Page, focus::area(shown.response.rect));
        }
        // The pointer moving over a region focuses it (not while a search is typed: its letters would become keys).
        if !self.prompt().is_some_and(|p| p.takes_text())
            && let Some(region) = focus::under_pointer(ui, pointed, &self.regions)
            && region != self.focus
        {
            self.focus = region;
            ui.ctx().request_repaint();
        }
    }
}

/// `--shot NAME OUT.png [--scale S] [--size WxH] [--theme FILE]`; returns the error to print.
fn take_shot(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let name = args.next().ok_or("--shot needs a specimen name")?;
    let out = PathBuf::from(args.next().ok_or("--shot needs an output path")?);
    let (mut scale, mut size, mut theme) = (1.0, (900.0, 500.0), Theme::desk());
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--scale" => scale = value()?.parse().map_err(|_| "bad --scale")?,
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size is WxH")?;
                size = (w.parse().map_err(|_| "bad width")?, h.parse().map_err(|_| "bad height")?);
            }
            "--theme" => theme = deskkit::file::load(&PathBuf::from(value()?))?,
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    shot::render(&name, &out, size, scale, &theme)
}

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--list") => specimens::ALL.iter().for_each(|s| println!("{}", s.name)),
        Some("--shot") => {
            if let Err(e) = take_shot(args) {
                eprintln!("gallery: {e}");
                std::process::exit(1);
            }
        }
        Some(other) => {
            eprintln!("gallery: unknown argument `{other}`");
            std::process::exit(2);
        }
        None => {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default().with_title("gallery").with_inner_size([1200.0, 700.0]),
                ..Default::default()
            };
            return eframe::run_native(
                "gallery",
                options,
                Box::new(|cc| {
                    deskkit::file::install_watched(&cc.egui_ctx);
                    Ok(Box::new(Gallery::new()))
                }),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskkit::{focus::Area, prompt::Mode};
    use egui::Modifiers;

    /// A key going down.
    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
    }

    /// A gallery with the sidebar on the left and the page on the right, as drawn.
    fn gallery() -> Gallery {
        let mut g = Gallery::new();
        let area = |left, right| Area { left, top: 0.0, right, bottom: 500.0 };
        g.regions.add(Region::Side, area(0.0, 200.0));
        g.regions.add(Region::Page, area(200.0, 900.0));
        g
    }

    #[test]
    fn shift_and_a_motion_key_moves_the_focus() {
        let mut g = gallery();
        assert!(g.focus == Region::Page);
        g.on_event(&press(Key::J, Modifiers::SHIFT));
        assert!(g.focus == Region::Side);
        g.on_event(&press(Key::L, Modifiers::SHIFT));
        assert!(g.focus == Region::Page);
        // Nothing further right; a plain motion key does not move the focus.
        g.on_event(&press(Key::L, Modifiers::SHIFT));
        g.on_event(&press(Key::J, Modifiers::NONE));
        assert!(g.focus == Region::Page);
    }

    #[test]
    fn in_the_single_view_any_focus_key_leads_to_the_other_region() {
        let mut g = gallery();
        g.on_event(&press(Key::V, Modifiers::NONE));
        assert!(g.single);
        g.regions.clear();
        g.on_event(&press(Key::K, Modifiers::SHIFT));
        assert!(g.focus == Region::Side);
    }

    #[test]
    fn the_keys_open_the_panes_and_the_prompts_of_the_focused_region() {
        let mut g = gallery();
        g.on_event(&press(Key::J, Modifiers::SHIFT));
        g.on_event(&press(Key::Semicolon, Modifiers::NONE));
        assert!(g.tweaking);
        g.on_event(&press(Key::Questionmark, Modifiers::SHIFT));
        assert!(g.help);
        g.on_event(&press(Key::Escape, Modifiers::NONE));
        assert!(!g.help);
        // The sort list of the sidebar takes its letters.
        g.on_event(&press(Key::S, Modifiers::NONE));
        assert!(g.side.mode == Mode::Sort);
        g.on_event(&press(Key::A, Modifiers::NONE));
        assert!(g.alphabetical && g.side.idle());
        // Search takes over; with the letters typed, the motion keys do not move the focus.
        g.on_event(&press(Key::F, Modifiers::NONE));
        assert!(g.side.takes_text());
        g.on_event(&press(Key::L, Modifiers::SHIFT));
        assert!(g.focus == Region::Side);
        // Escape closes the search; with nothing open, the next drops the tweak panel, then the highlight.
        g.on_event(&press(Key::Escape, Modifiers::NONE));
        assert!(g.side.idle());
        g.on_event(&press(Key::Escape, Modifiers::NONE));
        assert!(!g.tweaking && g.side.item);
        g.on_event(&press(Key::Escape, Modifiers::NONE));
        assert!(!g.side.item);
    }

    #[test]
    fn the_pages_prompt_gets_the_keys_when_it_is_focused() {
        let mut g = gallery();
        // "album grid" is first and has a grid prompt.
        g.on_event(&press(Key::F, Modifiers::NONE));
        assert!(g.state.grid.takes_text() && !g.side.takes_text());
        g.on_event(&press(Key::Escape, Modifiers::NONE));
        g.on_event(&press(Key::S, Modifiers::NONE));
        g.on_event(&press(Key::T, Modifiers::NONE));
        assert!(g.state.grid.idle());
    }
}
