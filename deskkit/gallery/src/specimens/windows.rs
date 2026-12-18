//! The windows' card.

use super::*;

/// The windows' list in `room` (a column, or the small area the mini view has), as `event` leaves it.
pub(super) fn lone_windows(ui: &mut Ui, cx: &Ctx, room: egui::Rect, event: Option<WindowEvent>, search_left: bool) {
    let rect = room;
    let mut windows = Windows::default();
    if let Some(event) = event {
        windows.got(event);
    }
    if search_left {
        windows.prompt.leave_field();
    }
    windows.show(
        ui,
        Place { rect, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
        |_, _| None,
    );
}

/// The area a mini view gives a card.
pub(super) fn small_card(ui: &mut Ui) -> egui::Rect {
    hub::look(ui, None);
    let room = ui.available_rect_before_wrap();
    egui::Rect::from_min_size(room.min + egui::vec2(24.0, 24.0), egui::vec2(700.0, 400.0))
}

pub(super) fn fake_windows() -> WindowEvent {
    let window = |id, app: &str, title: &str, workspace: &str, focused| Window {
        id,
        app: app.into(),
        title: title.into(),
        workspace: workspace.into(),
        focused,
    };
    WindowEvent::Listed(vec![
        window(1, "rio", "~/desk: cargo build", "A", true),
        window(
            2,
            "firefox",
            "A page with a title far too long to fit on one line of the list, Mozilla Firefox",
            "F",
            false,
        ),
        window(3, "mpdgrid", "mpdgrid", "V", false),
        window(4, "org.telegram.desktop", "Telegram", "X", false),
        window(5, "zapfast", "", "Z", false),
    ])
}

pub(super) fn hub_windows(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(fake_windows()), true);
}

/// The windows' search just opened: the field shown, empty.
pub(super) fn hub_windows_search(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let rect = lone_column(ui);
    let mut windows = Windows::default();
    windows.got(fake_windows());
    windows.prompt.open_search();
    let place = Place { rect, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false };
    windows.show(ui, place, |_, _| None);
}

pub(super) fn hub_windows_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, None, false);
}

pub(super) fn hub_windows_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(WindowEvent::Listed(Vec::new())), false);
}

pub(super) fn hub_windows_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let failed = WindowEvent::Failed("The compositor shows windows only to the hub it starts itself".into());
    let room = lone_column(ui);
    lone_windows(ui, cx, room, Some(failed), false);
}

pub(super) fn hub_windows_small(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let room = small_card(ui);
    lone_windows(ui, cx, room, Some(fake_windows()), true);
}
