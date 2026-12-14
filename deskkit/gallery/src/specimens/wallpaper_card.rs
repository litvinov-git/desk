//! The wallpaper's card.

use super::*;

pub(super) fn fake_pictures() -> PictureEvent {
    let names = [
        "Dark/leaves_dark",
        "Dark/rock",
        "Light/a picture with a name far too long for its tile",
        "forest",
        "mountains",
        "sea",
        "snow",
        "stars",
        "street",
    ];
    let pictures = names.map(|name| Item { path: format!("/w/{name}.jpg").into(), name: name.into() }).to_vec();
    PictureEvent::Listed { pictures, folder: "~/Pictures/Wallpapers".into(), current: Some("/w/Dark/rock.jpg".into()) }
}

/// The pictures' grid, with stand-in small copies; the last one has none yet. The card is made on the specimen's first
/// frame, from `events` and `then`.
pub(super) fn lone_pictures(
    ui: &mut Ui,
    st: &mut State,
    cx: &Ctx,
    name: &'static str,
    room: (egui::Rect, f32),
    events: Vec<PictureEvent>,
    then: impl FnOnce(&mut Pictures),
) {
    let (rect, scale) = room;
    let pictures = st.cards.entry(name).or_insert_with(|| {
        let mut pictures = Pictures::default();
        events.into_iter().for_each(|event| pictures.got(event));
        then(&mut pictures);
        pictures
    });
    let ctx = ui.ctx().clone();
    let thumbnail = |path: &std::path::Path| {
        let name = path.to_string_lossy();
        (!name.ends_with("street.jpg")).then(|| landscape(&ctx, &mut st.covers, fake_hash(&name)))
    };
    pictures.show(
        ui,
        Place { rect, scale, unit: scale, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
        thumbnail,
    );
}

pub(super) fn hub_pictures(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "listed", room, vec![fake_pictures()], |_| {});
}

pub(super) fn hub_pictures_listing(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "listing", room, Vec::new(), |_| {});
}

pub(super) fn hub_pictures_empty(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let none = PictureEvent::Listed { pictures: Vec::new(), folder: "~/Pictures/Wallpapers".into(), current: None };
    let note = PictureEvent::Note("No directory ~/Pictures/Wallpapers: set `wallpapers` in hub.toml".into());
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "empty", room, vec![none, note], |_| {});
}

pub(super) fn hub_pictures_busy(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "busy", room, vec![fake_pictures(), PictureEvent::Busy], |_| {});
}

pub(super) fn hub_pictures_failed(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let failed = PictureEvent::Failed("theme.toml has a mistake in it, so it was left as it is".into());
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "failed", room, vec![fake_pictures(), failed], |_| {});
}

pub(super) fn hub_pictures_folder(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let room = lone_column(ui);
    lone_pictures(ui, st, cx, "folder", room, vec![fake_pictures()], |pictures| {
        pictures.panel(deskkit::nav::Direction::Right);
    });
}

pub(super) fn hub_pictures_small(ui: &mut Ui, st: &mut State, cx: &Ctx) {
    let note = pictures::overridden(&["lock.toml"]).map(PictureEvent::Note);
    let room = small_card(ui);
    lone_pictures(ui, st, cx, "small", room, [Some(fake_pictures()), note].into_iter().flatten().collect(), |_| {});
}

/// A stand-in for a picture's small copy, of its shape: kept beside the covers, under numbers of its own.
pub(super) fn landscape(ctx: &egui::Context, cache: &mut HashMap<u64, TextureHandle>, seed: u64) -> TextureHandle {
    let load = || {
        let (width, height) = (160_u16, 100_u16);
        let shade = |x: u16, y: u16| {
            let far = |shift: u32| ((seed >> shift) % 90) as u16;
            let hill = y > 55 + (x * (1 + far(3) % 3) + far(9)) % 60 / 3;
            let dim = if hill { 3 } else { 1 };
            let part = |base: u16| ((base + y / 2) / dim) as u8;
            egui::Color32::from_rgb(part(40 + far(0)), part(40 + far(16)), part(60 + far(24)))
        };
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| shade(x, y))).collect();
        let image = egui::ColorImage::new([width.into(), height.into()], pixels);
        ctx.load_texture("landscape", image, egui::TextureOptions::LINEAR)
    };
    cache.entry(seed).or_insert_with(load).clone()
}
