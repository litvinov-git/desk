//! Open windows: `deskkit::windows` over `crate::toplevels`, with the applications' icons.

use std::collections::HashMap;

use deskkit::{
    hub,
    keys::Keymap,
    prompt::Prompt,
    windows::{Act, Windows},
};
use egui::{Context, Event, TextureHandle, TextureOptions, Ui};

use super::{Place, Tool};
use crate::{
    apps::{self, App},
    icons::{self, Lookup},
    toplevels::Picker,
};

#[derive(Default)]
pub struct Wrk {
    pub widget: Windows,
    live: Option<Context>,
    picker: Option<Picker>,
    /// A window was gone to.
    done: bool,
    icons: Icons,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<Act>,
}

/// The pictures of the windows' applications, loaded once each. Empty where nothing runs.
#[derive(Default)]
struct Icons {
    apps: Vec<App>,
    lookup: Option<Lookup>,
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Icons {
    fn get(&mut self, ctx: &Context, app: &str) -> Option<TextureHandle> {
        let lookup = self.lookup.as_ref()?;
        let apps = &self.apps;
        let load = || {
            let px = (hub::ICON * 2.0) as u32;
            let kind = app_of(apps, app).map_or("", |a| a.kind);
            let names = [name_of(apps, app).unwrap_or_default(), kind, icons::GENERIC];
            let picture = icons::first(lookup, &names, px)?;
            let image = egui::ColorImage::from_rgba_premultiplied(picture.size, &picture.rgba);
            Some(ctx.load_texture(format!("window-{app}"), image, TextureOptions::LINEAR))
        };
        self.textures.entry(app.to_string()).or_insert_with(load).clone()
    }
}

/// The icon's name for the windows of `app`: that of the desktop file of this id, or whose id ends in it
/// (`telegram` and `org.telegram.desktop` do not match, `org.kde.dolphin` and `dolphin` do); else the id itself. The id
/// is whatever the window's program says, so one that is a path is not looked up: it would name a file to read.
fn name_of<'a>(apps: &'a [App], app: &'a str) -> Option<&'a str> {
    match app_of(apps, app) {
        Some(a) => Some(&a.icon),
        None => (!app.contains('/')).then_some(app),
    }
}

/// The application whose windows are those of `app`.
fn app_of<'a>(apps: &'a [App], app: &str) -> Option<&'a App> {
    let is = |id: &str| id.eq_ignore_ascii_case(app);
    let ends = |id: &str| id.rsplit('.').next().is_some_and(is);
    apps.iter().find(|a| is(&a.id)).or_else(|| apps.iter().find(|a| ends(&a.id) || is(&a.name)))
}

impl Wrk {
    fn ask(&mut self, act: Act) {
        self.done |= matches!(act, Act::Focus(_));
        let Some(picker) = &self.picker else {
            #[cfg(test)]
            self.sent.push(act);
            return;
        };
        picker.ask(act);
    }
}

impl Tool for Wrk {
    fn go_live(&mut self, ctx: &Context) {
        self.live = Some(ctx.clone());
    }

    fn open(&mut self) {
        self.widget = Windows::default();
        self.done = false;
        self.picker = self.live.clone().map(|ctx| Picker::new(move || ctx.request_repaint()));
        if self.picker.is_some() {
            // Read anew: applications come and go.
            self.icons = Icons { apps: apps::load(), lookup: Some(Lookup::new()), textures: HashMap::new() };
        }
    }

    fn close(&mut self) {
        self.picker = None;
        self.widget = Windows::default();
        self.icons = Icons::default();
    }

    fn update(&mut self) {
        for event in self.picker.iter().flat_map(Picker::take) {
            self.widget.got(event);
        }
    }

    fn prompt(&self) -> &Prompt {
        &self.widget.prompt
    }

    fn event(&mut self, event: &Event, keys: &Keymap) -> bool {
        self.widget.event(event, keys)
    }

    fn show(&mut self, ui: &mut Ui, p: Place) {
        let icons = &mut self.icons;
        let act = self
            .widget
            .show(ui, p.rect, p.scale, p.unit, p.keys, p.focused, p.pointed, p.help, |ctx, app| icons.get(ctx, app));
        if let Some(act) = act {
            self.ask(act);
        }
    }

    fn done(&mut self) -> bool {
        std::mem::take(&mut self.done)
    }

    fn info(&self) -> Vec<(String, String)> {
        let windows = self.widget.windows();
        let mut info = Vec::new();
        if !windows.is_empty() {
            info.push(("open".into(), windows.len().to_string()));
        }
        if let Some(focused) = windows.iter().find(|w| w.focused) {
            info.push(("focused".into(), if focused.title.is_empty() { &focused.app } else { &focused.title }.clone()));
        }
        info
    }
}

#[cfg(test)]
mod tests {
    use deskkit::windows::{Event as Got, Window};

    use super::*;

    #[test]
    fn going_to_a_window_ends_the_visit_and_closing_one_does_not() {
        let mut wrk = Wrk::default();
        wrk.open();
        let window = Window { id: 3, app: "foot".into(), title: "zsh".into(), workspace: "A".into(), focused: true };
        wrk.widget.got(Got::Listed(vec![window]));
        wrk.ask(Act::Close(3));
        assert!(!wrk.done());
        wrk.ask(Act::Focus(3));
        assert!(wrk.done() && !wrk.done());
        assert_eq!(wrk.sent, [Act::Close(3), Act::Focus(3)]);
        assert_eq!(wrk.info(), [("open".into(), "1".into()), ("focused".into(), "zsh".into())]);
    }

    #[test]
    fn a_windows_icon_is_its_applications() {
        let app = |id: &str, name: &str, icon: &str| App {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            keywords: String::new(),
            icon: icon.into(),
            kind: "",
            exec: String::new(),
            terminal: false,
            added: 0,
        };
        let apps = [app("org.kde.dolphin", "Dolphin", "system-file-manager"), app("foot", "Foot", "terminal")];
        assert_eq!(name_of(&apps, "foot"), Some("terminal"));
        assert_eq!(name_of(&apps, "Dolphin"), Some("system-file-manager"));
        assert_eq!(name_of(&apps, "zapfast"), Some("zapfast"));
        assert_eq!(name_of(&apps, "/home/a/secret.svg"), None);
    }
}
