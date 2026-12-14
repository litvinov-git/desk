//! The screens of their own: the grant prompt, the lock, the screenshot overlay.

use super::*;

pub(super) fn grant_prompt(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let row = |label: &str, value: &str| (label.to_string(), value.to_string());
    let content = grant::Content {
        rows: vec![
            row("Asked by", "/usr/bin/cctl (process 4121)"),
            row("Says it runs", "/usr/bin/claude"),
            row("Access", "see the windows, take screenshots, press keys, manage windows, start programs"),
            row("Lasts", "until it exits or is revoked, and covers everything it starts"),
        ],
        typed: 6,
        layout: "English (US)".into(),
        ..Default::default()
    };
    grant::draw(ui.painter(), ui.max_rect(), &content, &deskkit::theme::Palette::desk());
}

/// The grant prompt after a wrong password, with Caps Lock on and a command too long for a line.
pub(super) fn grant_failed(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let row = |label: &str, value: &str| (label.to_string(), value.to_string());
    let content = grant::Content {
        rows: vec![
            row("Asked by", "/home/someone/.local/share/a/very/long/path/to/a/build/of/cctl (process 4121)"),
            row(
                "Says it runs",
                "/usr/bin/sh -c 'while true; do cctl screenshot; sleep 60; done' (120 more characters)",
            ),
            row("Access", "see the windows"),
            row("Lasts", "30 minutes"),
        ],
        layout: "Russian".into(),
        caps_lock: true,
        message: Some("Wrong password".into()),
        ..Default::default()
    };
    grant::draw(ui.painter(), ui.max_rect(), &content, &deskkit::theme::Palette::desk());
}

pub(super) fn lock_content() -> lock::Content {
    lock::Content {
        time: "14:07".into(),
        date: "Saturday, 12 December".into(),
        battery: Some(Battery { percent: 82, plugged: false }),
        layout: "English (US)".into(),
        ..Default::default()
    }
}

/// The lock screen as it comes up.
pub(super) fn lock_screen(ui: &mut Ui, _: &mut State, _: &Ctx) {
    lock::draw(ui.painter(), ui.max_rect(), &lock_content());
}

/// The lock screen over a wallpaper: stand-in shapes, dimmed as the lock's command dims a picture by default.
pub(super) fn lock_wallpaper(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let area = ui.max_rect();
    let painter = &ui.painter_at(area);
    painter.rect_filled(area, 0.0, egui::Color32::from_rgb(0x50, 0x62, 0x78));
    let at = |x: f32, y: f32| area.min + area.size() * egui::vec2(x, y);
    painter.circle_filled(at(0.3, 0.35), area.height() * 0.4, egui::Color32::from_rgb(0x70, 0x60, 0x4c));
    painter.circle_filled(at(0.75, 0.8), area.height() * 0.45, egui::Color32::from_rgb(0x3c, 0x54, 0x40));
    lock::draw(painter, area, &lock::Content { wallpaper: true, ..lock_content() });
}

/// The lock screen with a password being typed, on a charger.
pub(super) fn lock_typing(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content { typed: 9, battery: Some(Battery { percent: 100, plugged: true }), ..lock_content() };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The lock screen while the password is checked.
pub(super) fn lock_checking(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content { typed: 9, checking: true, ..lock_content() };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The lock screen after a failure: a long message and more typed than there are dots, Caps Lock on, a low battery and
/// a long layout name.
pub(super) fn lock_failed(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let content = lock::Content {
        typed: 40,
        battery: Some(Battery { percent: 8, plugged: false }),
        layout: "English (US, intl., with dead keys and a name that goes on past its room)".into(),
        caps_lock: true,
        message: Some("The account is locked due to 3 failed logins.\n(10 minutes left to unlock)".into()),
        ..lock_content()
    };
    lock::draw(ui.painter(), ui.max_rect(), &content);
}

/// The password field in each of its states.
pub(super) fn password_fields(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let field = |typed, checking, failed| password::Field { typed, checking, failed, ..Default::default() };
    for (name, state) in [
        ("empty", field(0, false, false)),
        ("typing", field(6, false, false)),
        ("more than fit", field(40, false, false)),
        ("checking", field(6, true, false)),
        ("wrong", field(0, false, true)),
        ("a code, shown", password::Field { shown: Some("4821"), hint: Some("PIN"), ..Default::default() }),
        ("a code to type", password::Field { hint: Some("Passkey"), ..Default::default() }),
    ] {
        ui.weak(name);
        let (rect, _) = ui.allocate_exact_size(password::SIZE, Sense::hover());
        password::draw(ui.painter(), rect, state, &palette);
    }
    ui.weak("under it");
    let (rect, _) = ui.allocate_exact_size(egui::vec2(password::SIZE.x, password::UNDER), Sense::hover());
    let above = rect.translate(egui::vec2(0.0, -password::SIZE.y));
    let above = egui::Rect::from_min_size(above.min, password::SIZE);
    let low = Some(Battery { percent: 8, plugged: false });
    password::under(ui.painter(), above, "English (US)", true, low, &palette);
}

/// The overlay choosing one of several windows on one of several monitors.
pub(super) fn capture_window(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    let lit = egui::Rect::from_min_size(area.min + egui::vec2(20.0, 80.0), egui::vec2(420.0, 280.0)).intersect(area);
    capture::shade(ui.painter(), area, Some(lit), &palette);
    let entries = capture::entries(&Default::default(), true, capture::Target::Window);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(lit), &entries, &palette, capture::Bar { avoid: false, shimmer: None });
}

/// The screenshot overlay choosing a region, over a stand-in for the frozen picture: two windows.
pub(super) fn capture_overlay(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    let at = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(area.min + egui::vec2(x, y), egui::vec2(w, h)).intersect(area)
    };
    let painter = ui.painter().clone();
    painter.rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    painter.rect_filled(at(20.0, 20.0, 420.0, 340.0), 0.0, egui::Color32::from_rgb(0xc9, 0xa0, 0x9a));
    painter.rect_filled(at(460.0, 20.0, 380.0, 340.0), 0.0, egui::Color32::from_rgb(0x98, 0xc4, 0x9c));
    let lit = at(200.0, 90.0, 440.0, 200.0);
    capture::shade(&painter, area, Some(lit), &palette);
    let entries = capture::entries(&Default::default(), true, capture::Target::Region);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(lit), &entries, &palette, capture::Bar { avoid: true, shimmer: None });
}

/// The overlay as it opens: the whole screen slightly veiled, the light half way through the guide's text.
pub(super) fn capture_start(ui: &mut Ui, _: &mut State, _: &Ctx) {
    let palette = deskkit::theme::Palette::desk();
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, egui::Color32::from_rgb(0x40, 0x48, 0x58));
    ui.painter().rect_filled(area, 0.0, capture::veil(&palette));
    let entries = capture::entries(&Default::default(), true, capture::Target::Screen);
    let entries: Vec<_> = entries.into_iter().map(|(entry, _)| entry).collect();
    capture::draw(ui, area, Some(area), &entries, &palette, capture::Bar { avoid: false, shimmer: Some(0.5) });
}
