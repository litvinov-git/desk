//! What the popups need that is neither Wayland nor drawing: the daemon's notifications as deskkit's, where the cards are
//! on the surface (the input region and what a pointer is over), when the picture next changes, and which button does
//! what. All of it is plain data in and out, so it is tested without a compositor.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use deskkit::notification::{self, Image, Notification, Urgency};
use egui::{ColorImage, Pos2, Rect};
use notif_core::{Millis, Shown, Timeout, Urgency as Level, markup};

/// How wide the surface is: the card, with a little room at each side so that its edge is never cut.
pub const SURFACE_WIDTH: f32 = notification::WIDTH + 20.0;

/// What the surface can be at most, in points: a stack taller than this is cut off by the screen anyway.
pub const MOST_HEIGHT: f32 = 4000.0;

/// The longest file taken as a picture, so that a notification cannot make the popup read a huge file.
const LARGEST_FILE: u64 = 8 << 20;

/// The side, in pixels, that a picture is made at most (the daemon bounds `image-data` the same).
const SIDE: u32 = 256;

/// The slowest the expiry line is moved on: a popup is a quiet thing, not an animation.
pub const SLOWEST_STEP: Duration = Duration::from_millis(100);

/// One notification as the popup holds it: what deskkit draws, and what moves it.
#[derive(Clone)]
pub struct Card {
    pub id: u32,
    pub rev: u64,
    pub notification: Notification,
    pub timeout: Option<Timeout>,
    /// When it came, in Unix seconds: its "time" is how long ago.
    pub unix: u64,
}

/// What the presenter was handed, with the moment it arrived.
#[derive(Clone)]
pub struct Frame {
    pub cards: Vec<Card>,
    pub waiting: usize,
    /// The daemon's clock when the list was made, and ours then.
    pub clock: Millis,
    pub at: std::time::Instant,
}

/// The pictures already made, by notification and revision, so that a notification keeps its texture while it is
/// shown and its file is read once.
#[derive(Default)]
pub struct Pictures(HashMap<u32, (u64, Option<Image>)>);

impl Pictures {
    /// The cards of `shown`, in order. A picture is made only for what has none yet (or a new revision).
    pub fn cards(&mut self, shown: &[Shown]) -> Vec<Card> {
        let cards: Vec<Card> = shown
            .iter()
            .map(|s| {
                let id = s.notification.id;
                let image = match self.0.get(&id) {
                    Some((rev, image)) if *rev == s.rev => image.clone(),
                    _ => {
                        let image = picture(s);
                        self.0.insert(id, (s.rev, image.clone()));
                        image
                    }
                };
                card(s, image)
            })
            .collect();
        self.0.retain(|id, _| cards.iter().any(|c| c.id == *id));
        cards
    }
}

fn card(s: &Shown, image: Option<Image>) -> Card {
    let n = &s.notification;
    let notice = &n.notice;
    let body = if s.markup { markup::plain(&notice.body) } else { notice.body.clone() };
    let notification = Notification {
        id: u64::from(n.id),
        app: notice.app_name.clone(),
        title: notice.summary.clone(),
        body,
        urgency: match notice.hints.urgency {
            Level::Critical => Urgency::Critical,
            _ => Urgency::Normal,
        },
        image,
        progress: notice.hints.value.map(|v| f32::from(v.min(100)) / 100.0),
        ..Notification::default()
    };
    Card { id: n.id, rev: s.rev, notification, timeout: s.timeout, unix: n.time }
}

/// How long ago, as a popup says it: "now", "3 m", "2 h", "5 d".
pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{} m", seconds / 60),
        3600..86400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86400),
    }
}

/// The notifications as they are at `clock` (the daemon's clock) and `unix`: the time and the line that runs out.
pub fn at(cards: &[Card], clock: Millis, unix: u64) -> Vec<Notification> {
    cards
        .iter()
        .map(|c| Notification {
            time: ago(c.unix, unix),
            expiry: c.timeout.map(|t| t.left(clock)),
            ..c.notification.clone()
        })
        .collect()
}

/// The area the popups go in and how high the surface is, with or without a card of the system's UI above them: the
/// popups start [`notification::SystemCard::space`] lower, and a card alone is as high as itself.
pub fn stack_area(
    ui: &egui::Ui,
    area: Rect,
    shown: &[Notification],
    more: usize,
    card: Option<&notification::SystemCard>,
) -> (f32, Rect) {
    let below = below_card(area, card);
    let stack = notification::stack_height(ui, shown, more);
    let height = match (card, shown.is_empty()) {
        (Some(card), true) => stack + card.height(),
        (Some(card), false) => stack + card.space(),
        (None, _) => stack,
    };
    (height.ceil(), below)
}

/// `area` less what a card of the system's UI takes at its top, if there is one.
pub fn below_card(area: Rect, card: Option<&notification::SystemCard>) -> Rect {
    match card {
        Some(card) => Rect::from_min_max(area.min + egui::vec2(0.0, card.space()), area.max),
        None => area,
    }
}

/// Where the cards are on the surface, and how high it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub height: f32,
    pub rects: Vec<(u32, Rect)>,
}

impl Layout {
    /// The notification the pointer is over, at `at` in the surface's points.
    pub fn card_at(&self, at: Pos2) -> Option<u32> {
        self.rects.iter().find(|(_, rect)| rect.contains(at)).map(|(id, _)| *id)
    }

    /// The cards as whole-point rectangles `(x, y, width, height)` for the input region: a little outside, never
    /// inside, so that a click on a card's edge is the card's.
    pub fn region(&self) -> Vec<(i32, i32, i32, i32)> {
        self.rects
            .iter()
            .map(|(_, r)| {
                let (x0, y0) = (r.min.x.floor() as i32, r.min.y.floor() as i32);
                let (x1, y1) = (r.max.x.ceil() as i32, r.max.y.ceil() as i32);
                (x0, y0, x1 - x0, y1 - y0)
            })
            .collect()
    }
}

/// What a pointer button does to the card under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// The left button: opens it (its `default` action, else dismisses it).
    Open,
    /// The right button: dismisses it, as mako's `on-button-right` does.
    Dismiss,
}

/// linux/input-event-codes.h: BTN_LEFT, BTN_RIGHT. The middle button does nothing, as in mako.
pub fn click(button: u32) -> Option<Click> {
    match button {
        0x110 => Some(Click::Open),
        0x111 => Some(Click::Dismiss),
        _ => None,
    }
}

/// How long until the picture is next different: the expiry line moving a pixel (but not oftener than
/// [`SLOWEST_STEP`]), or a "time" changing its words. `None` when nothing moves: then nothing wakes.
/// `pixels` is how long a full line is on the screen.
pub fn next_change(cards: &[Card], clock: Millis, unix: u64, pixels: f32) -> Option<Duration> {
    let line = cards.iter().filter_map(|c| c.timeout).filter(|t| t.deadline > clock).map(|t| {
        let per_pixel = (t.total as f64 / f64::from(pixels.max(1.0))).max(1.0);
        Duration::from_millis(per_pixel as u64).max(SLOWEST_STEP)
    });
    let words = cards.iter().map(|c| {
        let age = unix.saturating_sub(c.unix);
        let next = match age {
            0..60 => 60,
            60..3600 => (age / 60 + 1) * 60,
            3600..86400 => (age / 3600 + 1) * 3600,
            _ => (age / 86400 + 1) * 86400,
        };
        Duration::from_secs(next - age)
    });
    line.chain(words).min()
}

/// What a card's picture is: the hint's pixels, else the file of `image-path` (or `app_icon`) if it is one.
fn picture(s: &Shown) -> Option<Image> {
    let notice = &s.notification.notice;
    if let Some(image) = &notice.hints.image {
        return rgba(image.width, image.height, &image.rgba);
    }
    let path = notice.hints.image_path.as_deref().filter(|p| !p.is_empty());
    path.into_iter().chain(Some(notice.app_icon.as_str()).filter(|p| !p.is_empty())).find_map(|name| {
        let file = find_file(name)?;
        load(&file)
    })
}

/// A file or `file://` URI, or an icon's name looked up as a PNG in `hicolor` and the pixmaps.
fn find_file(name: &str) -> Option<PathBuf> {
    let name = name.strip_prefix("file://").unwrap_or(name);
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    if name.contains('/') {
        return None;
    }
    let data = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut bases: Vec<PathBuf> = vec![base::data_home()?];
    bases.extend(data.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    bases.push(PathBuf::from("/usr/share"));
    let sizes = ["128x128", "96x96", "64x64", "256x256", "48x48", "scalable"];
    bases.iter().find_map(|base| {
        sizes
            .iter()
            .map(|size| base.join("icons/hicolor").join(size).join("apps").join(format!("{name}.png")))
            .chain([base.join("pixmaps").join(format!("{name}.png"))])
            .find(|p| p.is_file())
    })
}

fn load(path: &Path) -> Option<Image> {
    if path.metadata().ok()?.len() > LARGEST_FILE {
        return None;
    }
    let decoded = image::open(path).ok()?;
    let decoded = if decoded.width().max(decoded.height()) > SIDE { decoded.thumbnail(SIDE, SIDE) } else { decoded };
    let rgba = decoded.to_rgba8();
    rgba_from(rgba.width(), rgba.height(), rgba.as_raw())
}

fn rgba(width: u32, height: u32, bytes: &[u8]) -> Option<Image> {
    rgba_from(width, height, bytes)
}

fn rgba_from(width: u32, height: u32, bytes: &[u8]) -> Option<Image> {
    let (w, h) = (width as usize, height as usize);
    (w > 0 && h > 0 && bytes.len() == w * h * 4)
        .then(|| Image { pixels: Arc::new(ColorImage::from_rgba_unmultiplied([w, h], bytes)), round: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn layout() -> Layout {
        let rect = |y: f32, h: f32| Rect::from_min_size(pos2(10.0, y), vec2(300.0, h));
        Layout { height: 200.0, rects: vec![(7, rect(24.0, 60.0)), (3, rect(94.0, 70.5))] }
    }

    #[test]
    fn the_pointer_is_over_the_card_it_is_in_and_over_nothing_in_the_gaps() {
        let l = layout();
        assert_eq!(l.card_at(pos2(100.0, 30.0)), Some(7));
        assert_eq!(l.card_at(pos2(100.0, 100.0)), Some(3));
        assert_eq!(l.card_at(pos2(100.0, 89.0)), None, "between the cards");
        assert_eq!(l.card_at(pos2(5.0, 30.0)), None, "beside them");
        assert_eq!(l.card_at(pos2(100.0, 10.0)), None, "above");
    }

    #[test]
    fn the_input_region_is_the_cards_and_rounds_outwards() {
        assert_eq!(layout().region(), vec![(10, 24, 300, 60), (10, 94, 300, 71)]);
        assert!(Layout::default().region().is_empty());
    }

    #[test]
    fn left_opens_right_dismisses_the_rest_does_nothing() {
        assert_eq!(click(0x110), Some(Click::Open));
        assert_eq!(click(0x111), Some(Click::Dismiss));
        assert_eq!(click(0x112), None);
        assert_eq!(click(0x113), None);
    }

    #[test]
    fn how_long_ago_is_said_in_one_unit() {
        assert_eq!(ago(100, 100), "now");
        assert_eq!(ago(100, 159), "now");
        assert_eq!(ago(100, 160), "1 m");
        assert_eq!(ago(0, 3 * 3600 + 5), "3 h");
        assert_eq!(ago(0, 2 * 86400), "2 d");
        assert_eq!(ago(500, 100), "now", "a clock that went back");
    }

    fn card_with(timeout: Option<Timeout>, unix: u64) -> Card {
        Card { id: 1, rev: 1, notification: Notification::default(), timeout, unix }
    }

    #[test]
    fn the_line_runs_out_with_the_time_left() {
        let t = Timeout { total: 5000, deadline: 6000 };
        let shown = at(&[card_with(Some(t), 0)], 3500, 0);
        assert_eq!(shown[0].expiry, Some(0.5));
        assert_eq!(at(&[card_with(None, 0)], 3500, 0)[0].expiry, None);
        assert_eq!(at(&[card_with(Some(t), 0)], 9000, 0)[0].expiry, Some(0.0), "past its time");
    }

    #[test]
    fn nothing_wakes_for_a_notification_that_stays_and_says_now_only_until_the_minute() {
        // No timeout: only its "now" turning into "1 m" is to come, at the minute.
        let wake = next_change(&[card_with(None, 100)], 0, 130, 300.0);
        assert_eq!(wake, Some(Duration::from_secs(30)));
        assert_eq!(next_change(&[], 0, 0, 300.0), None);
    }

    #[test]
    fn the_line_is_moved_a_pixel_at_a_time_but_never_faster_than_ten_times_a_second() {
        let slow = Timeout { total: 30_000, deadline: 30_000 };
        let fast = Timeout { total: 1_000, deadline: 1_000 };
        // 30 s over 300 pixels: a pixel every 100 ms; 1 s over 300: every 3 ms, held to 100 ms.
        assert_eq!(next_change(&[card_with(Some(slow), 0)], 0, 0, 300.0), Some(Duration::from_millis(100)));
        assert_eq!(next_change(&[card_with(Some(fast), 0)], 0, 0, 300.0), Some(Duration::from_millis(100)));
        let long = Timeout { total: 300_000, deadline: 300_000 };
        assert_eq!(next_change(&[card_with(Some(long), 0)], 0, 0, 300.0), Some(Duration::from_millis(1000)));
        // Over its time: the daemon is about to close it; no line to move.
        assert_eq!(next_change(&[card_with(Some(slow), 0)], 40_000, 0, 300.0), Some(Duration::from_secs(60)));
    }

    #[test]
    fn a_picture_needs_its_pixels() {
        assert!(rgba_from(2, 2, &[0; 16]).is_some());
        assert!(rgba_from(2, 2, &[0; 15]).is_none());
        assert!(rgba_from(0, 2, &[]).is_none());
    }

    #[test]
    fn a_missing_or_relative_name_is_no_file() {
        assert!(find_file("/nonexistent/x.png").is_none());
        assert!(find_file("../x").is_none());
    }
}
