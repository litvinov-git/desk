//! Notifications: the popup card, the stack of popups at the top centre of the screen, and the notification center, the
//! hub's column that lists what was shown. Ported from `deskkit/mockup/free/saved/notifications-images.html` (the popup)
//! and `deskkit/mockup/free/hub-notifications.html` (the center).
//!
//! The data is deskkit's own ([`Notification`]); the daemon's types are mapped to it by whoever shows them. This module
//! asks ([`Act`]); the app does it and tells what there is ([`Center::got`]). A popup has no key and no button: it is
//! seen, and a click opens it. The center's cards are the same cards listed, and its keys are its own.

use std::{collections::HashMap, sync::Arc};

use egui::{
    Align, Color32, ColorImage, Context, CursorIcon, FontId, Galley, Layout, Rect, Response, Sense, Stroke, StrokeKind,
    TextFormat, TextureHandle, TextureOptions, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use fastframe_fonts::Weight;

use crate::{
    card::{self, Card, Say},
    hub::{self, Hint, Place},
    input, items,
    keys::{Bind, Keymap},
    prompt::Prompt,
    routing::{self, Listed, Over},
    theme::{self, oled},
    widgets,
};

/// How wide a popup is.
pub const WIDTH: f32 = 300.0;
/// The room between a card's border and its text.
const PAD: f32 = 11.0;
/// An image's side, and the room between it and the text.
const THUMB: f32 = 56.0;
const GAP: f32 = 12.0;
/// A card's image is rounded by this much; a face is a circle.
const IMAGE_RADIUS: f32 = 6.0;
/// The room between the popups, and above the first.
const BETWEEN: f32 = 10.0;
const TOP: f32 = 24.0;
/// The room between two cards of the center.
const LISTED: f32 = 8.0;
/// The height of a bar, and of an action's pill.
const BAR: f32 = 6.0;
const PILL: f32 = 26.0;

/// The center's keys, which are letters: dismiss, read, clear, do not disturb, and the answers to clearing.
pub const DISMISS: char = 'x';
pub const READ: char = 'r';
pub const CLEAR: char = 'c';
pub const DND: char = 'd';
const YES: char = 'y';
const NO: char = 'n';

/// How much the sender says it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    /// Marked by a dot, and shown even while the user does not want to be disturbed.
    Critical,
}

/// A picture of a notification: a screenshot, a cover, a face.
#[derive(Clone)]
pub struct Image {
    pub pixels: Arc<ColorImage>,
    /// A face is round.
    pub round: bool,
}

/// What a notification can be asked to do besides being opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The sender's name for it, in [`Act::Invoke`].
    pub id: String,
    pub name: String,
}

/// One notification as it is shown.
#[derive(Clone, Default)]
pub struct Notification {
    /// The app's name for it, in [`Act`].
    pub id: u64,
    pub app: String,
    /// When, as said: "now", "3 m", "14:06".
    pub time: String,
    pub title: String,
    pub body: String,
    pub urgency: Urgency,
    pub image: Option<Image>,
    /// A level, 0 to 1 (a volume, a download): drawn as a bar.
    pub progress: Option<f32>,
    /// How much of its time is left, 0 to 1: a thin line along the popup's bottom edge.
    pub expiry: Option<f32>,
    /// Not seen in the center yet.
    pub unread: bool,
    /// What the center lists it under, as written: "Today", "Yesterday". The list is in order, so a group is a run.
    pub group: String,
    /// What the center's selected card offers.
    pub actions: Vec<Action>,
}

impl std::fmt::Debug for Notification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // What is written is private: it is never printed.
        write!(f, "Notification({}, {})", self.id, self.app)
    }
}

/// The textures of the pictures, made once each and dropped with their notification.
#[derive(Default)]
pub struct Textures(HashMap<u64, (usize, TextureHandle)>);

impl Textures {
    /// The texture of a notification's picture, if it has one.
    pub fn get(&mut self, ctx: &Context, n: &Notification) -> Option<TextureHandle> {
        let image = n.image.as_ref()?;
        let at = Arc::as_ptr(&image.pixels) as usize;
        let kept = self.0.get(&n.id).filter(|(was, _)| *was == at);
        let (_, texture) = match kept {
            Some(kept) => kept.clone(),
            None => {
                let texture = ctx.load_texture("notification", image.pixels.clone(), TextureOptions::LINEAR);
                self.0.insert(n.id, (at, texture.clone()));
                (at, texture)
            }
        };
        Some(texture)
    }

    /// Drops the textures of the notifications that `kept` does not name.
    pub fn retain(&mut self, kept: impl Fn(u64) -> bool) {
        self.0.retain(|id, _| kept(*id));
    }
}

// ---- The card ------------------------------------------------------------------------------------------------------

/// How a card is drawn.
#[derive(Clone, Copy, Default)]
struct Look {
    /// In the center: has the highlight (a brighter border, and its actions).
    lit: bool,
    /// In the center: seen already (a softer title and border).
    read: bool,
    /// A popup: its time left is shown.
    popup: bool,
}

fn font(ctx: &Context, size: f32, weight: Weight) -> FontId {
    FontId::new(size, theme::weighted(ctx, weight))
}

fn galley(
    ui: &Ui,
    text: &str,
    (size, weight, color): (f32, Weight, Color32),
    width: f32,
    rows: usize,
    line: f32,
) -> Arc<Galley> {
    let format =
        TextFormat { font_id: font(ui.ctx(), size, weight), color, line_height: Some(line), ..Default::default() };
    let mut job = LayoutJob::single_section(text.into(), format);
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: rows, break_anywhere: false, ..Default::default() };
    ui.painter().layout_job(job)
}

/// A card laid out: its texts wrapped and its height known.
struct Laid {
    width: f32,
    height: f32,
    app: Arc<Galley>,
    time: Arc<Galley>,
    title: Arc<Galley>,
    body: Option<Arc<Galley>>,
    /// The text's width.
    main: f32,
    image: bool,
    /// Where the actions' row starts, from the card's top.
    actions: Option<f32>,
}

fn lay(ui: &Ui, n: &Notification, width: f32, look: Look, actions: bool) -> Laid {
    let image = n.image.is_some();
    let inner = width - 2.0 - 2.0 * PAD;
    let main = inner - if image { THUMB + GAP } else { 0.0 };
    let (ink, dim, soft) = (widgets::ink(ui), widgets::dim(ui), widgets::soft(ui));
    let time = galley(ui, &n.time, (12.0, Weight::Regular, dim), 1e4, 1, 12.0);
    let dot = if n.urgency == Urgency::Critical { 13.0 } else { 0.0 };
    let room = main - time.size().x - 8.0 - dot;
    let app = galley(ui, &n.app.to_uppercase(), (12.0, Weight::Regular, dim), room, 1, 12.0);
    let title = if look.read {
        galley(ui, &n.title, (14.0, Weight::Regular, soft), main, 2, 17.5)
    } else {
        galley(ui, &n.title, (14.0, Weight::Medium, ink), main, 2, 17.5)
    };
    let body = (!n.body.is_empty()).then(|| galley(ui, &n.body, (12.5, Weight::Regular, dim), main, 2, 16.875));
    let mut text = 12.0 + 6.0 + title.size().y;
    if let Some(body) = &body {
        text += 2.0 + body.size().y;
    }
    if n.progress.is_some() {
        text += 9.0 + BAR;
    }
    let mut content = text.max(if image { THUMB } else { 0.0 });
    let actions = (actions && look.lit && !n.actions.is_empty()).then(|| {
        let at = 1.0 + PAD + content + 10.0;
        content += 10.0 + PILL;
        at
    });
    Laid { width, height: content + 2.0 * PAD + 2.0, app, time, title, body, main, image, actions }
}

/// The colour of a card's border: the edge of the key caps; the line's for one that was read; brighter for the highlighted.
fn border(ui: &Ui, look: Look) -> Color32 {
    match (look.lit, look.read) {
        (true, _) => widgets::dim(ui),
        (false, true) => widgets::outline(ui),
        (false, false) => oled::EDGE,
    }
}

/// Draws a card in `rect`. Returns the index of the action that was clicked.
fn paint(
    ui: &mut Ui,
    rect: Rect,
    laid: &Laid,
    n: &Notification,
    texture: Option<&TextureHandle>,
    look: Look,
    keys: &[Option<char>],
) -> Option<usize> {
    let radius = theme::radius(ui.ctx());
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    let painter = ui.painter().clone();
    painter.rect_filled(rect, radius, widgets::ground(ui));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border(ui, look)), StrokeKind::Inside);
    let origin = rect.min + vec2(1.0 + PAD, 1.0 + PAD);

    // The line over the text: a dot if critical, the app, the time at the right.
    let middle = origin.y + 6.0;
    let mut x = origin.x;
    if n.urgency == Urgency::Critical {
        painter.circle_filled(pos2(x + 3.0, middle), 3.0, ink);
        x += 13.0;
    }
    painter.galley(pos2(x, middle - laid.app.size().y / 2.0), laid.app.clone(), dim);
    let time_at = pos2(origin.x + laid.main - laid.time.size().x, middle - laid.time.size().y / 2.0);
    painter.galley(time_at, laid.time.clone(), dim);

    let mut y = origin.y + 18.0;
    painter.galley(pos2(origin.x, y), laid.title.clone(), ink);
    y += laid.title.size().y;
    if let Some(body) = &laid.body {
        y += 2.0;
        painter.galley(pos2(origin.x, y), body.clone(), dim);
        y += body.size().y;
    }
    if let Some(level) = n.progress {
        let track = Rect::from_min_size(pos2(origin.x, y + 9.0), vec2(laid.main, BAR));
        painter.rect_filled(track, BAR / 2.0, widgets::outline(ui));
        let lit = track.width() * level.clamp(0.0, 1.0);
        if lit >= 1.0 {
            let lit = Rect::from_min_size(track.min, vec2(lit.max(BAR), BAR));
            painter.rect_filled(lit, BAR / 2.0, ink);
        }
    }
    if laid.image
        && let Some(texture) = texture
    {
        let (side, round) = (THUMB, n.image.as_ref().is_some_and(|i| i.round));
        let at = Rect::from_min_size(pos2(origin.x + laid.main + GAP, origin.y), vec2(side, side));
        let size = texture.resolution_vec2();
        // As much of the picture as fills the square, from its middle.
        let shown = size / size.x.min(size.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(1.0 / shown.x, 1.0 / shown.y));
        let corners = if round { side / 2.0 } else { IMAGE_RADIUS };
        egui::Image::new(texture).uv(uv).fit_to_exact_size(at.size()).corner_radius(corners).paint_at(ui, at);
        if !round {
            painter.rect_stroke(at, corners, Stroke::new(1.0, widgets::outline(ui)), StrokeKind::Inside);
        }
    }
    if look.popup
        && let Some(left) = n.expiry
    {
        // A line along the bottom edge, kept off the corners.
        let bottom = rect.bottom() - 1.5;
        let (from, span) = (rect.left() + radius / 2.0 + 1.0, rect.width() - radius - 2.0);
        painter.hline(from..=from + span * left.clamp(0.0, 1.0), bottom, Stroke::new(1.0, dim));
    }

    let mut clicked = None;
    if let Some(at) = laid.actions {
        let row = Rect::from_min_size(
            pos2(origin.x, rect.top() + at),
            vec2(laid.main + if laid.image { GAP + THUMB } else { 0.0 }, PILL),
        );
        let builder = UiBuilder::new().scope_id(ui.scope_id().with(("actions", n.id))).max_rect(row);
        let mut line = ui.new_child(builder.layout(Layout::left_to_right(Align::Center)));
        line.spacing_mut().item_spacing.x = 8.0;
        for (i, action) in n.actions.iter().enumerate() {
            let key = keys.get(i).copied().flatten().map(|k| k.to_string());
            if widgets::pill(&mut line, &action.name, key.as_deref(), false).clicked() {
                clicked = Some(i);
            }
        }
    }
    clicked
}

/// The popup card for `n`, [`WIDTH`] wide, in `ui`. A click on it is the response's. `texture` is its picture's
/// ([`Textures::get`]).
pub fn popup(ui: &mut Ui, n: &Notification, texture: Option<&TextureHandle>) -> Response {
    let look = Look { popup: true, ..Look::default() };
    let laid = lay(ui, n, WIDTH, look, false);
    let (rect, response) = ui.allocate_exact_size(vec2(laid.width, laid.height), Sense::click());
    paint(ui, rect, &laid, n, texture, look, &[]);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// How high a popup is.
pub fn popup_height(ui: &Ui, n: &Notification) -> f32 {
    lay(ui, n, WIDTH, Look { popup: true, ..Look::default() }, false).height
}

/// The "+ N more" line under a stack that was cut.
fn more_line(ui: &mut Ui, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, MORE), Sense::hover());
    let at = pos2(rect.left() + PAD, rect.center().y);
    widgets::text(
        ui.painter(),
        at,
        egui::Align2::LEFT_CENTER,
        &format!("+ {count} more"),
        12.0,
        Weight::Regular,
        widgets::dim(ui),
        WIDTH,
    );
}

/// The height of the "+ N more" line.
const MORE: f32 = 20.0;

/// How high a stack of popups is: what a surface for it is to be made of, in points.
pub fn stack_height(ui: &Ui, shown: &[Notification], more: usize) -> f32 {
    let cards: f32 = shown.iter().map(|n| popup_height(ui, n)).sum();
    let gaps = BETWEEN * (shown.len() + usize::from(more > 0)).saturating_sub(1) as f32;
    TOP + cards + gaps + if more > 0 { MORE } else { 0.0 }
}

/// Where the cards of a stack are: one rectangle per notification of `shown`, in `area`'s points. What a surface
/// takes as its input region, and what a pointer is tested against; [`stack`] puts the cards there.
pub fn stack_rects(ui: &Ui, area: Rect, shown: &[Notification]) -> Vec<(u64, Rect)> {
    let left = area.center().x - WIDTH / 2.0;
    let mut y = area.top() + TOP;
    shown
        .iter()
        .map(|n| {
            let height = popup_height(ui, n);
            let rect = Rect::from_min_size(pos2(left, y), vec2(WIDTH, height));
            y += height + BETWEEN;
            (n.id, rect)
        })
        .collect()
}

/// The popups of `shown`, newest first, stacked at the top centre of `area`, 10 apart, with a "+ N more" line
/// under them where `more` were left out. Returns the one that was clicked.
pub fn stack(ui: &mut Ui, area: Rect, shown: &[Notification], more: usize, textures: &mut Textures) -> Option<u64> {
    let mut clicked = None;
    let rects = stack_rects(ui, area, shown);
    let place = |ui: &mut Ui, rect: Rect, add: &mut dyn FnMut(&mut Ui)| {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        add(&mut child);
    };
    for (n, (_, rect)) in shown.iter().zip(&rects) {
        let texture = textures.get(ui.ctx(), n);
        place(ui, *rect, &mut |ui| {
            if popup(ui, n, texture.as_ref()).clicked() {
                clicked = Some(n.id);
            }
        });
    }
    if more > 0 {
        let y = rects.last().map_or(area.top() + TOP, |(_, r)| r.bottom() + BETWEEN);
        let rect = Rect::from_min_size(pos2(area.center().x - WIDTH / 2.0, y), vec2(WIDTH, MORE));
        place(ui, rect, &mut |ui| more_line(ui, more));
    }
    clicked
}

/// A level shown for a moment (the volume, the brightness): not a notification, so it has no time, no line and no click.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelCard {
    /// What it is the level of: "Volume".
    pub label: String,
    /// 0 to 1.
    pub level: f32,
    /// Muted: the figure says so and the knob is dim.
    pub muted: bool,
}

/// How high a level card is, and the room it takes in a stack: the cards under it start this far below its top.
pub const LEVEL_HEIGHT: f32 = 2.0 * (PAD + 1.0) + 14.0 + 12.0 + 20.0;
pub const LEVEL_SPACE: f32 = LEVEL_HEIGHT + BETWEEN;

/// A card of the system's own UI, shown for a moment above the popups: not a notification, so it has no time, no line
/// and no click. One variant for each kind the desktop has; a new kind adds its own card and a line to each method.
#[derive(Clone, Debug, PartialEq)]
pub enum SystemCard {
    Level(LevelCard),
}

impl SystemCard {
    /// How high the card is.
    pub fn height(&self) -> f32 {
        match self {
            SystemCard::Level(_) => LEVEL_HEIGHT,
        }
    }

    /// What it takes in a stack: the popups below it start this far under its top.
    pub fn space(&self) -> f32 {
        self.height() + BETWEEN
    }
}

/// The system card at the top centre of `area`, where the first popup would be. With popups, they go below it: give
/// [`stack`] an area that starts [`SystemCard::space`] lower.
pub fn system(ui: &mut Ui, area: Rect, card: &SystemCard) {
    match card {
        SystemCard::Level(card) => level(ui, area, card),
    }
}

/// The level card's place at the top centre of `area`, where the first popup would be.
pub fn level_rect(area: Rect) -> Rect {
    Rect::from_min_size(pos2(area.center().x - WIDTH / 2.0, area.top() + TOP), vec2(WIDTH, LEVEL_HEIGHT))
}

/// The level card, drawn into the place [`level_rect`] gives. With popups, they go below it: give [`stack`] an area
/// that starts [`LEVEL_SPACE`] lower.
pub fn level(ui: &mut Ui, area: Rect, card: &LevelCard) {
    let rect = level_rect(area);
    let radius = theme::radius(ui.ctx());
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    let painter = ui.painter().clone();
    painter.rect_filled(rect, radius, widgets::ground(ui));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, oled::EDGE), StrokeKind::Inside);
    let origin = rect.min + vec2(1.0 + PAD, 1.0 + PAD);
    let main = WIDTH - 2.0 * (1.0 + PAD);
    let middle = origin.y + 7.0;
    widgets::text(
        &painter,
        pos2(origin.x, middle),
        egui::Align2::LEFT_CENTER,
        &card.label.to_uppercase(),
        12.0,
        Weight::Regular,
        dim,
        main,
    );
    let figure =
        if card.muted { "muted".to_string() } else { format!("{}%", (card.level.clamp(0.0, 1.0) * 100.0).round()) };
    widgets::text(
        &painter,
        pos2(origin.x + main, middle),
        egui::Align2::RIGHT_CENTER,
        &figure,
        12.0,
        Weight::Regular,
        if card.muted { dim } else { ink },
        main,
    );
    // The slider as the widgets draw it, with nothing to grab: the keys set the level, not the pointer.
    let (left, right) = (origin.x + 7.0, origin.x + main - 7.0);
    let y = origin.y + 14.0 + 12.0 + 10.0;
    let track = Rect::from_min_max(pos2(left, y - BAR / 2.0), pos2(right, y + BAR / 2.0));
    painter.rect_filled(track, BAR / 2.0, widgets::outline(ui));
    let lit = track.width() * card.level.clamp(0.0, 1.0);
    if lit >= 1.0 && !card.muted {
        painter.rect_filled(Rect::from_min_size(track.min, vec2(lit.max(BAR), BAR)), BAR / 2.0, ink);
    }
    let knob = pos2(track.left() + lit, y);
    painter.circle_filled(knob, 10.0, widgets::ground(ui));
    painter.circle_filled(knob, 7.0, if card.muted { widgets::dim(ui) } else { ink });
}

// ---- The center ----------------------------------------------------------------------------------------------------

/// What the app reports.
#[derive(Clone, Debug)]
pub enum Event {
    /// What there is, newest first, and whether the user is not to be disturbed.
    Listed { items: Vec<Notification>, dnd: bool },
    /// There is no notification service: one line to say why.
    Off(String),
}

/// What is to be done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Enter or a click: the notification's own action, if it has one. It is read.
    Open(u64),
    Dismiss(u64),
    Read(u64),
    /// Drop them all.
    Clear,
    /// One of the card's actions.
    Invoke {
        id: u64,
        action: String,
    },
    /// Turn do not disturb on or off.
    Dnd(bool),
}

/// The keys of the center for the keybinds list, as (key, what it does).
pub fn key_pairs() -> [(String, String); 4] {
    let key = |c: char| c.to_ascii_uppercase().to_string();
    [
        (key(DISMISS), "Notification: dismiss".into()),
        (key(READ), "Notification: mark as read".into()),
        (key(CLEAR), "Notification: clear all".into()),
        (key(DND), "Notification: do not disturb".into()),
    ]
}

/// The keys a card's actions are called by, in order: the first letter of its name that nothing else uses, else a digit.
/// An action without one (more than the letters and digits there are) is reached by the pointer only.
pub fn action_keys(actions: &[Action], keys: &Keymap) -> Vec<Option<char>> {
    let motion = keys.motion.iter().map(|b| b.key.as_str());
    let mut taken: Vec<String> =
        [keys.search.key.as_str(), keys.sort.key.as_str()].into_iter().chain(motion).map(str::to_string).collect();
    taken.extend([DISMISS, READ, CLEAR, DND, YES, NO, 'q'].map(String::from));
    let mut free = |c: char| {
        let free = !taken.contains(&c.to_string());
        if free {
            taken.push(c.to_string());
        }
        free
    };
    actions
        .iter()
        .map(|a| {
            let letters = a.name.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase());
            letters.chain('1'..='9').find(|&c| free(c))
        })
        .collect()
}

/// The center's list and its state.
pub struct Center {
    pub prompt: Prompt,
    items: Vec<Notification>,
    /// The first list is on its way.
    listing: bool,
    off: Option<String>,
    dnd: bool,
    /// Whether to drop everything is being asked.
    clearing: bool,
    /// The notification the highlight was put on.
    chosen: Option<u64>,
    textures: Textures,
}

impl Default for Center {
    /// The list awaited, the newest notification highlighted. The search is not typed into at once: its letters are the
    /// center's keys, so it opens with its key.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        Self {
            prompt,
            items: Vec::new(),
            listing: true,
            off: None,
            dnd: false,
            clearing: false,
            chosen: None,
            textures: Textures::default(),
        }
    }
}

impl Center {
    /// Takes in what the app reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed { items, dnd } => {
                self.textures.retain(|id| items.iter().any(|n| n.id == id));
                (self.items, self.dnd, self.listing, self.off) = (items, dnd, false, None);
                self.clearing &= !self.items.is_empty();
                let listed = self.listed();
                self.prompt.keep_on(&mut self.chosen, |&id| listed.iter().position(|&i| self.items[i].id == id));
            }
            // Without the service there is nothing to list: what was listed is dropped with its pictures.
            Event::Off(why) => {
                (self.items, self.textures, self.chosen) = (Vec::new(), Textures::default(), None);
                (self.off, self.listing, self.clearing) = (Some(why), false, false);
            }
        }
    }

    /// Whether the user is not to be disturbed.
    pub fn dnd(&self) -> bool {
        self.dnd
    }

    /// How many are unread.
    pub fn unread(&self) -> usize {
        self.items.iter().filter(|n| n.unread).count()
    }

    /// The notifications listed, as positions in all of them: all, or the search's matches, best first.
    fn listed(&self) -> Vec<usize> {
        let said: Vec<String> = match self.prompt.searching() {
            true => self.items.iter().map(|n| format!("{} {} {}", n.app, n.title, n.body)).collect(),
            false => Vec::new(),
        };
        self.prompt.matches(said.iter()).unwrap_or_else(|| (0..self.items.len()).collect())
    }

    /// Nothing is open over the list: Esc with nothing searched for leaves the list.
    pub fn at_rest(&self) -> bool {
        !self.clearing
    }

    /// Closes what is open over the list, as when the focus leaves.
    pub fn leave(&mut self) {
        self.clearing = false;
    }

    /// While the center has no keys, a highlight on the first card is not on that notification in particular: the
    /// next one that comes is the first and has it. Otherwise a card that came to rest on the first before anybody looked
    /// would keep it as newer ones come in above, and the center would open on the oldest.
    fn rest(&mut self, focused: bool) {
        if !focused && self.prompt.selected == 0 {
            self.chosen = None;
        }
    }

    /// The highlighted notification, in all of them.
    fn highlighted(&self) -> Option<usize> {
        let at = self.prompt.item.then_some(self.prompt.selected)?;
        self.listed().get(at).copied()
    }

    fn dismiss(&mut self, at: usize) -> Act {
        let id = self.items.remove(at).id;
        self.textures.retain(|kept| kept != id);
        (self.chosen, self.prompt.reveal) = (None, true);
        Act::Dismiss(id)
    }

    fn read(&mut self, at: usize) -> Option<Act> {
        let n = &mut self.items[at];
        std::mem::take(&mut n.unread).then_some(Act::Read(n.id))
    }

    fn open(&mut self, at: usize) -> Act {
        self.items[at].unread = false;
        Act::Open(self.items[at].id)
    }

    /// Asks whether to drop everything.
    pub fn ask_clear(&mut self) {
        if !self.items.is_empty() {
            // The answer's letters are not typed into the search.
            self.prompt.leave_field();
            self.clearing = true;
        }
    }

    /// The answer to that.
    pub fn answer(&mut self, yes: bool) -> Option<Act> {
        self.leave();
        yes.then(|| {
            self.items.clear();
            self.textures = Textures::default();
            (self.chosen, self.prompt.top) = (None, true);
            Act::Clear
        })
    }

    fn toggle_dnd(&mut self) -> Act {
        self.dnd = !self.dnd;
        Act::Dnd(self.dnd)
    }

    /// A key while the center has the focus. Returns what is to be done, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> (Option<Act>, bool) {
        let repeated = matches!(event, egui::Event::Key { repeat: true, .. });
        if self.clearing {
            return match input::typed(event) {
                Some(YES) => (self.answer(true), false),
                Some(NO) => (self.answer(false), false),
                _ => {
                    // Esc or a move goes back to the list.
                    if !matches!(routing::over(keys, event, &self.prompt), Over::Stay) {
                        self.leave();
                    }
                    (None, false)
                }
            };
        }
        if !self.prompt.takes_text()
            && !repeated
            && let Some(letter) = input::typed(event)
        {
            let at = self.highlighted();
            let act = match letter {
                DISMISS => at.map(|at| self.dismiss(at)),
                READ => at.and_then(|at| self.read(at)),
                CLEAR => {
                    self.ask_clear();
                    return (None, false);
                }
                DND => Some(self.toggle_dnd()),
                _ => at.and_then(|at| {
                    let n = &self.items[at];
                    let at = action_keys(&n.actions, keys).iter().position(|k| *k == Some(letter))?;
                    Some(Act::Invoke { id: n.id, action: n.actions[at].id.clone() })
                }),
            };
            if act.is_some() {
                return (act, false);
            }
        }
        let help = hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help;
        (None, help)
    }

    /// Draws the center in `place.rect`. Returns what Enter, a click or a pill asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let hint = hub::search_hint(self.items.len(), "notification", "notifications");
        let (enter, dismiss, read, clear) = (bind("enter"), bind("x"), bind("r"), bind("c"));
        let more: Vec<Hint> = match self.items.is_empty() {
            true => Vec::new(),
            false => vec![(enter, "Open"), (dismiss, "Dismiss"), (read, "Read"), (clear, "Clear all")],
        };
        let card = Card { taken: self.clearing, more: &more, ..Card::new("notifications", &hint) };
        let mut parts = card.show(ui, &place, &mut self.prompt);
        // While the search is typed into, letters type: none is underlined.
        let keyed = place.focused && !place.help && !self.prompt.takes_text();
        let mut act = self.head(&mut parts.head, keyed);

        let listed = self.listed();
        let room = parts.body.max_rect();
        let mut list = hub::list_ui(ui, room, "notifications list");
        if listed.is_empty() {
            let none = match () {
                () if self.prompt.searching() => "Nothing found",
                () if self.listing => "Listing…",
                () if self.off.is_some() => self.off.as_deref().unwrap_or_default(),
                () => "No notifications",
            };
            hub::nothing(&mut list, none);
        }
        // The highlight goes with its notification when a new list orders them differently, unless nobody has the keys
        // and it is on the first: then it stays on the first, which is the newest.
        self.rest(place.focused);
        let items = &self.items;
        self.prompt.keep_on(&mut self.chosen, |&id| listed.iter().position(|&i| items[i].id == id));
        // Under the heads of its group, with the group's count; a search lists by how well they match, not by time.
        let heads = !self.prompt.searching();
        let count = |at: usize| listed.iter().filter(|&&i| items[i].group == items[listed[at]].group).count();
        let (textures, ctx) = (&mut self.textures, ui.ctx().clone());
        let mut invoked = None;
        let width = list.available_width();
        let picked = items::list_measured(
            &mut list,
            &mut self.prompt,
            place.focused && !place.help,
            place.pointed,
            listed.len(),
            100.0,
            |ui, i, lit| {
                let n = &items[listed[i]];
                let first = i == 0 || items[listed[i - 1]].group != n.group;
                if heads && first {
                    group_head(ui, &n.group, count(i), i == 0);
                }
                let look = Look { lit, read: !n.unread, popup: false };
                let laid = lay(ui, n, width, look, true);
                let (rect, response) = ui.allocate_exact_size(vec2(width, laid.height), Sense::click());
                let texture = textures.get(&ctx, n);
                let keys = action_keys(&n.actions, place.keys);
                let clicked = paint(ui, rect, &laid, n, texture.as_ref(), look, &keys);
                if let Some(at) = clicked {
                    invoked = Some(Act::Invoke { id: n.id, action: n.actions[at].id.clone() });
                }
                ui.add_space(LISTED);
                response.on_hover_cursor(CursorIcon::PointingHand)
            },
        );
        self.chosen = listed.get(self.prompt.selected).map(|&i| self.items[i].id);
        if let Some(asked) = invoked {
            act = Some(asked);
            ui.ctx().request_repaint();
        } else if let Some(&at) = picked.and_then(|at| listed.get(at))
            && !self.clearing
        {
            act = Some(self.open(at));
            self.prompt.close_after_play();
        }
        act
    }

    /// The line over the list: the question before dropping all, or the do-not-disturb switch.
    fn head(&mut self, ui: &mut Ui, keyed: bool) -> Option<Act> {
        if self.clearing {
            let says = match self.items.len() {
                1 => "Clear the only notification?".to_string(),
                n => format!("Clear all {n} notifications?"),
            };
            let yes = card::confirm(ui, &says, ("Yes", Some(YES)), ("No", Some(NO)));
            return yes.and_then(|yes| self.answer(yes));
        }
        if let Some(why) = &self.off {
            Say::Error(why).show(ui);
            return None;
        }
        if disturb(ui, self.dnd, keyed) {
            ui.ctx().request_repaint();
            return Some(self.toggle_dnd());
        }
        None
    }
}

fn bind(key: &str) -> Bind {
    key.parse().expect("a key")
}

/// The head of a group of the center: its name and how many there are in it.
fn group_head(ui: &mut Ui, name: &str, count: usize, first: bool) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), 12.0 + if first { 8.0 } else { 16.0 } + 8.0), Sense::hover());
    let y = rect.bottom() - 8.0 - 6.0;
    let dim = widgets::dim(ui);
    let (left, right) = (rect.left() + 4.0, rect.right() - 4.0);
    let painter = ui.painter();
    widgets::text(
        painter,
        pos2(left, y),
        egui::Align2::LEFT_CENTER,
        &name.to_uppercase(),
        12.0,
        Weight::SemiBold,
        dim,
        right - left,
    );
    widgets::text(
        painter,
        pos2(right, y),
        egui::Align2::RIGHT_CENTER,
        &count.to_string(),
        12.0,
        Weight::Medium,
        dim,
        60.0,
    );
}

/// The do-not-disturb row: a switch and its name, with its key underlined while it would work. Says whether it was
/// clicked.
fn disturb(ui: &mut Ui, on: bool, keyed: bool) -> bool {
    let (ink, dim) = (widgets::ink(ui), widgets::dim(ui));
    let size = 13.0;
    let name = "Do not disturb";
    let (bright, rest) = if on { (ink, ink) } else { (dim, dim) };
    let key = DND.to_string();
    let job = widgets::marked(
        &key,
        name,
        font(ui.ctx(), size, Weight::Regular),
        if keyed { ink } else { bright },
        rest,
        keyed,
    );
    let text = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(vec2(26.0 + 10.0 + text.size().x + 4.0, 28.0), Sense::click());
    let switch = Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(26.0, 14.0));
    let painter = ui.painter();
    painter.rect_stroke(switch, 7.0, Stroke::new(1.0, if on { dim } else { oled::EDGE }), StrokeKind::Inside);
    let knob =
        if on { pos2(switch.right() - 7.0, switch.center().y) } else { pos2(switch.left() + 7.0, switch.center().y) };
    painter.circle_filled(knob, 4.0, if on { ink } else { dim });
    painter.galley(pos2(rect.left() + 36.0, rect.center().y - text.size().y / 2.0), text, dim);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event as Input, Key, Modifiers};

    fn note(id: u64, group: &str) -> Notification {
        Notification {
            id,
            app: "App".into(),
            title: format!("Title {id}"),
            group: group.into(),
            unread: true,
            ..Default::default()
        }
    }

    fn listed(ids: &[u64]) -> Center {
        let mut center = Center::default();
        center.got(Event::Listed { items: ids.iter().map(|&id| note(id, "Today")).collect(), dnd: false });
        center
    }

    fn press(center: &mut Center, key: Key) -> Option<Act> {
        let event =
            Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE };
        center.event(&event, &Keymap::default()).0
    }

    #[test]
    fn the_cards_of_a_stack_fill_the_height_a_surface_is_made_of() {
        let ctx = Context::default();
        let shown = [note(1, ""), note(2, ""), note(3, "")];
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 600.0));
        let mut seen = None;
        let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            let rects = stack_rects(ui, area, &shown);
            seen = Some((rects, stack_height(ui, &shown, 2)));
        });
        let (rects, height) = seen.unwrap();
        assert_eq!(rects.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(rects[0].1.min, pos2(10.0, TOP), "centred, below the top margin");
        assert_eq!(rects[1].1.top(), rects[0].1.bottom() + BETWEEN);
        assert_eq!(height, rects[2].1.bottom() + BETWEEN + MORE, "the '+ N more' line ends the surface");
    }

    #[test]
    fn the_highlight_stays_on_the_newest_until_somebody_has_the_keys() {
        let mut center = listed(&[1]);
        let list = |center: &mut Center, ids: &[u64]| {
            center.got(Event::Listed { items: ids.iter().map(|&id| note(id, "Today")).collect(), dnd: false });
        };
        // Drawn without the keys, with the highlight on the first: it is on nothing in particular.
        (center.chosen, center.prompt.top) = (Some(1), false);
        center.rest(false);
        list(&mut center, &[2, 1]);
        assert_eq!(center.prompt.selected, 0);
        assert_eq!(center.highlighted(), Some(0));
        assert_eq!(center.items[0].id, 2);
        // With the keys it goes with its notification, so that a key never acts on one that was not seen.
        (center.chosen, center.prompt.top) = (Some(2), false);
        center.rest(true);
        list(&mut center, &[3, 2, 1]);
        assert_eq!(center.prompt.selected, 1);
        assert_eq!(center.items[center.highlighted().unwrap()].id, 2);
    }

    #[test]
    fn dismiss_and_read_act_on_the_highlighted_one_only() {
        let mut center = listed(&[1, 2, 3]);
        assert_eq!(press(&mut center, Key::R), Some(Act::Read(1)));
        // Read already: nothing to ask.
        assert_eq!(press(&mut center, Key::R), None);
        assert_eq!(press(&mut center, Key::X), Some(Act::Dismiss(1)));
        assert_eq!(center.items.iter().map(|n| n.id).collect::<Vec<_>>(), [2, 3]);
        // Esc drops the highlight, and then no key acts on a card.
        center.prompt.item = false;
        assert_eq!(press(&mut center, Key::X), None);
    }

    #[test]
    fn clearing_is_asked_first_and_only_a_yes_does_it() {
        let mut center = listed(&[1, 2]);
        assert_eq!(press(&mut center, Key::C), None);
        assert!(!center.at_rest());
        assert_eq!(press(&mut center, Key::Enter), None);
        assert_eq!(press(&mut center, Key::Escape), None);
        assert!(center.at_rest() && center.items.len() == 2);
        press(&mut center, Key::C);
        assert_eq!(press(&mut center, Key::Y), Some(Act::Clear));
        assert!(center.items.is_empty());
    }

    #[test]
    fn do_not_disturb_toggles_and_the_search_keeps_its_letters() {
        let mut center = listed(&[1]);
        assert_eq!(press(&mut center, Key::D), Some(Act::Dnd(true)));
        assert_eq!(press(&mut center, Key::D), Some(Act::Dnd(false)));
        // While the search is typed into, its letters are not keys.
        center.prompt.open_search();
        assert_eq!(press(&mut center, Key::X), None);
        assert_eq!(center.items.len(), 1);
    }

    #[test]
    fn an_actions_key_is_the_first_letter_nothing_else_uses() {
        let action = |name: &str| Action { id: name.into(), name: name.into() };
        let keys =
            action_keys(&[action("Reply"), action("Mute"), action("Dismiss"), action("Reboot")], &Keymap::default());
        // R is Read's, D, I, S are taken (Dismiss falls to a digit), and Mute has M already.
        assert_eq!(keys, [Some('e'), Some('m'), Some('1'), Some('b')]);
        let mut seen = std::collections::HashSet::new();
        assert!(keys.iter().flatten().all(|k| seen.insert(*k)), "no letter twice");
    }

    #[test]
    fn a_card_calls_its_action_by_its_key() {
        let mut center = Center::default();
        let mut n = note(7, "Today");
        n.actions = vec![Action { id: "mute".into(), name: "Mute".into() }];
        center.got(Event::Listed { items: vec![n], dnd: false });
        assert_eq!(press(&mut center, Key::M), Some(Act::Invoke { id: 7, action: "mute".into() }));
    }

    #[test]
    fn the_highlight_stays_on_its_notification_when_a_new_one_comes() {
        let mut center = listed(&[1, 2]);
        center.prompt.top = false;
        (center.prompt.selected, center.chosen) = (1, Some(2));
        let items = [3, 1, 2].map(|id| note(id, "Today")).into();
        center.got(Event::Listed { items, dnd: false });
        assert_eq!(center.prompt.selected, 2);
    }

    #[test]
    fn the_stack_is_as_high_as_its_cards_and_gaps() {
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let shown = [note(1, ""), note(2, "")];
            let one = popup_height(ui, &shown[0]);
            assert_eq!(stack_height(ui, &shown, 0), TOP + 2.0 * one + BETWEEN);
            assert_eq!(stack_height(ui, &shown, 3), TOP + 2.0 * one + 2.0 * BETWEEN + MORE);
        });
    }
}
