//! The clipboard's card.

use super::*;

/// A clipboard's history: a long text, lines of code, an address, a picture and short ones.
pub(super) fn fake_clips() -> Vec<Clip> {
    let texts = [
        "cargo build --release --locked -p hub",
        "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n",
        "https://example.org/a/very/long/address/that/does/not/fit/on/one/row?with=parameters&and=more&of=them",
    ];
    let mut clips: Vec<Clip> = texts.iter().zip(1..).map(|(text, id)| Clip::text(id, (*text).into())).collect();
    let (width, height) = (320, 180);
    let pixels = (0..width * height)
        .map(|i| egui::Color32::from_rgb((i % width * 255 / width) as u8, (i / width * 255 / height) as u8, 0x90))
        .collect();
    let thumb = Arc::new(egui::ColorImage::new([width, height], pixels));
    clips.push(Clip::image(4, thumb, [2560, 1440], 1_830_000));
    let long = "A paragraph copied from somewhere, long enough to be wrapped over several lines in the preview. ";
    clips.push(Clip::text(5, long.repeat(40).into()));
    let short = ["litvinov", "#1d1f21", "Ünïcode — тоже текст", "42"];
    clips.extend(short.iter().zip(6..).map(|(text, id)| Clip::text(id, (*text).into())));
    clips
}

/// The history, brought into a state by `then` once: it is kept, as the textures of its pictures are.
pub(super) fn show_clips<F: FnOnce(&mut Clips)>(
    ui: &mut Ui,
    cx: &Ctx,
    (rect, scale, unit): (egui::Rect, f32, f32),
    events: Vec<ClipEvent>,
    then: F,
) {
    let id = egui::Id::unique(std::any::type_name::<F>());
    let kept = ui.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Option<Clips>>>>(id).clone());
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    let clips = kept.get_or_insert_with(|| {
        let mut clips = Clips::default();
        events.into_iter().for_each(|event| clips.got(event));
        then(&mut clips);
        clips
    });
    clips.show(
        ui,
        Place { rect, scale, unit, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
    );
}

pub(super) fn lone_clips(ui: &mut Ui, cx: &Ctx, events: Vec<ClipEvent>, then: impl FnOnce(&mut Clips)) {
    let (rect, scale) = lone_column(ui);
    show_clips(ui, cx, (rect, scale, scale), events, then);
}

pub(super) fn hub_clips(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    // The search left, so the keys show.
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.leave_field());
}

pub(super) fn hub_clips_picture(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.selected = 3);
}

pub(super) fn hub_clips_search(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.query = "lines".into());
}

pub(super) fn hub_clips_nothing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.query = "zzz".into());
}

pub(super) fn hub_clips_clear(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(fake_clips())], Clips::ask_clear);
}

pub(super) fn hub_clips_listing(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, Vec::new(), |_| {});
}

pub(super) fn hub_clips_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_clips(ui, cx, vec![ClipEvent::Listed(Vec::new())], |_| {});
}

pub(super) fn hub_clips_off(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let off = ClipEvent::Off("Not recording: the compositor has no data control".into());
    lone_clips(ui, cx, vec![off], |_| {});
}

/// The history in the mini hub's small card, which has no header over it, the preview beside the list.
pub(super) fn hub_mini_clips(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let areas = mini_card(ui);
    let unit = mini::list_unit(&areas, ui.ctx());
    let at = (areas.card, areas.scale, unit);
    show_clips(ui, cx, at, vec![ClipEvent::Listed(fake_clips())], |c| c.prompt.leave_field());
}
