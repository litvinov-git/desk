//! What a notification is: what the application sends (`Notice`), what the daemon keeps (`Notification`) and the
//! words of the specification (urgency, close reasons, images).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Milliseconds on the caller's monotonic clock. The core never reads a clock: whoever drives it says what time it is.
pub type Millis = u64;

/// The time as the caller knows it: `mono` drives timers, `unix` (seconds) stamps the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub mono: Millis,
    pub unix: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

impl Urgency {
    /// The `urgency` hint's byte: 0 low, 1 normal, 2 critical; anything else is taken as normal, as mako does.
    pub fn from_hint(byte: u8) -> Self {
        match byte {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::Critical => "critical",
        }
    }
}

/// Why a notification was closed: the numbers of `NotificationClosed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseReason {
    /// 1: its time ran out.
    Expired,
    /// 2: the user dismissed it (or invoked an action on it).
    Dismissed,
    /// 3: the application closed it with `CloseNotification`.
    Closed,
    /// 4: anything else.
    Undefined,
}

impl CloseReason {
    pub fn code(self) -> u32 {
        match self {
            Self::Expired => 1,
            Self::Dismissed => 2,
            Self::Closed => 3,
            Self::Undefined => 4,
        }
    }
}

/// An action: the key the application gets back, and the label the user reads. The key `default` is the one run by
/// clicking the notification itself and has no button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub key: String,
    pub label: String,
}

/// The `actions` array of `Notify` is `[key, label, key, label, ...]`; a key without a label is dropped.
pub fn actions_from_pairs<'a>(flat: impl IntoIterator<Item = &'a str>) -> Vec<Action> {
    let mut flat = flat.into_iter();
    let mut actions = Vec::new();
    while let (Some(key), Some(label)) = (flat.next(), flat.next()) {
        actions.push(Action { key: key.to_string(), label: label.to_string() });
    }
    actions
}

/// The longest side of an image kept; a bigger one is shrunk (box filter) by a whole factor.
pub const IMAGE_SIDE: u32 = 256;
/// The longest side of an image accepted at all, and the most bytes of it.
const IMAGE_LIMIT: i64 = 4096;
const IMAGE_BYTES: usize = 64 << 20;

/// A picture as RGBA bytes, straight (not premultiplied) alpha, `width * height * 4` of them.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

/// The `image-data` hint, `(iiibiiay)`, as it came.
#[derive(Debug, Clone)]
pub struct RawImage {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub has_alpha: bool,
    pub bits_per_sample: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

impl Image {
    /// Decodes the hint to RGBA, shrunk to [`IMAGE_SIDE`]. `None` for what the specification does not allow (8 bits
    /// per sample, 3 or 4 channels, rows that fit the data) and for sizes past a bound: a client cannot make the
    /// daemon hold more than a few hundred kilobytes per picture.
    pub fn from_raw(raw: &RawImage) -> Option<Image> {
        let (w, h, stride) = (i64::from(raw.width), i64::from(raw.height), i64::from(raw.rowstride));
        let channels = i64::from(raw.channels);
        let channels_ok = channels == 3 || channels == 4;
        if raw.bits_per_sample != 8 || !channels_ok || w < 1 || h < 1 || w > IMAGE_LIMIT || h > IMAGE_LIMIT {
            return None;
        }
        if stride < w * channels || (stride * (h - 1) + w * channels) as usize > raw.data.len() {
            return None;
        }
        if (w * h * 4) as usize > IMAGE_BYTES {
            return None;
        }
        let (w, h, stride, channels) = (w as usize, h as usize, stride as usize, channels as usize);
        let pixel = |x: usize, y: usize| -> [u32; 4] {
            let at = y * stride + x * channels;
            let alpha = if channels == 4 { raw.data[at + 3] } else { 255 };
            [raw.data[at].into(), raw.data[at + 1].into(), raw.data[at + 2].into(), alpha.into()]
        };
        let factor = (w.max(h)).div_ceil(IMAGE_SIDE as usize).max(1);
        let (ow, oh) = (w.div_ceil(factor), h.div_ceil(factor));
        let mut rgba = Vec::with_capacity(ow * oh * 4);
        for oy in 0..oh {
            for ox in 0..ow {
                // Colour weighed by alpha, so that a transparent pixel's colour does not tint the average.
                let (mut sum, mut weight, mut alpha, mut n) = ([0u32; 3], 0u32, 0u32, 0u32);
                for y in oy * factor..((oy + 1) * factor).min(h) {
                    for x in ox * factor..((ox + 1) * factor).min(w) {
                        let [r, g, b, a] = pixel(x, y);
                        sum[0] += r * a;
                        sum[1] += g * a;
                        sum[2] += b * a;
                        weight += a;
                        alpha += a;
                        n += 1;
                    }
                }
                for channel in sum {
                    rgba.push(((channel + weight / 2).checked_div(weight)).unwrap_or(0) as u8);
                }
                rgba.push(((alpha + n / 2) / n) as u8);
            }
        }
        Some(Image { width: ow as u32, height: oh as u32, rgba })
    }
}

/// What the hints of `Notify` say, the ones that are understood.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hints {
    pub urgency: Urgency,
    pub category: Option<String>,
    pub desktop_entry: Option<String>,
    /// Not kept in the history.
    pub transient: bool,
    /// Stays after an action is invoked.
    pub resident: bool,
    /// Progress, 0 to 100 (`value`).
    pub value: Option<u8>,
    /// `x-canonical-private-synchronous` (and `synchronous`): a notification of the same application with the same
    /// value is replaced.
    pub synchronous: Option<String>,
    /// `image-data`, decoded.
    pub image: Option<Arc<Image>>,
    /// `image-path`: a file path or a `file://` URI, or an icon name.
    pub image_path: Option<String>,
}

/// What an application sends with `Notify`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub app_name: String,
    /// 0 for a new notification.
    pub replaces_id: u32,
    /// An icon name or a path.
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<Action>,
    /// Milliseconds; -1 the daemon's default, 0 never.
    pub expire_timeout: i32,
    pub hints: Hints,
}

/// A notification the daemon holds: the notice with its id and the time it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u32,
    /// Unix seconds of the first arrival; a replacement keeps it.
    pub time: u64,
    pub notice: Notice,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(w: i32, h: i32, channels: i32, fill: impl Fn(usize) -> u8) -> RawImage {
        let stride = w * channels;
        RawImage {
            width: w,
            height: h,
            rowstride: stride,
            has_alpha: channels == 4,
            bits_per_sample: 8,
            channels,
            data: (0..(stride * h) as usize).map(fill).collect(),
        }
    }

    #[test]
    fn rgb_gets_an_opaque_alpha() {
        let image = Image::from_raw(&raw(2, 1, 3, |i| i as u8)).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, vec![0, 1, 2, 255, 3, 4, 5, 255]);
    }

    #[test]
    fn rowstride_padding_is_skipped() {
        let mut r = raw(1, 2, 4, |i| i as u8);
        r.rowstride = 8;
        r.data = vec![1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
        let image = Image::from_raw(&r).unwrap();
        assert_eq!(image.rgba, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let mut r = raw(2, 2, 4, |_| 0);
        r.data.pop();
        assert!(Image::from_raw(&r).is_none());
        let mut r = raw(2, 2, 4, |_| 0);
        r.bits_per_sample = 16;
        assert!(Image::from_raw(&r).is_none());
        let mut r = raw(2, 2, 4, |_| 0);
        r.channels = 2;
        assert!(Image::from_raw(&r).is_none());
        let mut r = raw(2, 2, 4, |_| 0);
        r.width = -1;
        assert!(Image::from_raw(&r).is_none());
        let mut r = raw(1, 1, 4, |_| 0);
        r.width = 100_000;
        r.rowstride = 400_000;
        assert!(Image::from_raw(&r).is_none());
    }

    #[test]
    fn big_pictures_are_shrunk_to_the_bound() {
        let image = Image::from_raw(&raw(1024, 512, 4, |_| 200)).unwrap();
        assert_eq!((image.width, image.height), (256, 128));
        assert_eq!(image.rgba.len(), 256 * 128 * 4);
        assert!(image.rgba.iter().all(|&b| b == 200));
    }

    #[test]
    fn transparent_pixels_do_not_tint() {
        // One opaque white and one transparent black pixel under one output pixel.
        let mut r = raw(2, 1, 4, |_| 0);
        r.width = 2;
        r.data = vec![255, 255, 255, 255, 0, 0, 0, 0];
        let r = RawImage { width: 2, height: 1, ..r };
        // Not shrunk (small), so identical; check the weighted path with a 512 wide picture instead.
        let mut wide = raw(512, 1, 4, |_| 0);
        for x in 0..256 {
            wide.data[x * 4..x * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
        let image = Image::from_raw(&wide).unwrap();
        assert_eq!(image.width, 256);
        assert_eq!(&image.rgba[..4], &[255, 255, 255, 255]);
        assert_eq!(image.rgba[(255) * 4 + 3], 0);
        assert!(Image::from_raw(&r).is_some());
    }

    #[test]
    fn action_pairs() {
        let actions = actions_from_pairs(["default", "Open", "x", "X", "odd"]);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[1], Action { key: "x".into(), label: "X".into() });
    }

    #[test]
    fn urgency_and_reasons() {
        assert_eq!(Urgency::from_hint(0), Urgency::Low);
        assert_eq!(Urgency::from_hint(2), Urgency::Critical);
        assert_eq!(Urgency::from_hint(9), Urgency::Normal);
        assert_eq!(CloseReason::Expired.code(), 1);
        assert_eq!(CloseReason::Dismissed.code(), 2);
        assert_eq!(CloseReason::Closed.code(), 3);
        assert_eq!(CloseReason::Undefined.code(), 4);
    }
}
