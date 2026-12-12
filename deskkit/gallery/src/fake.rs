//! Fake library data and fake covers for the specimens: enough albums and songs to fill a grid and a queue.

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// A fake album.
pub struct Album {
    pub name: String,
    pub artist: String,
    pub year: String,
    /// Picks the colours of its cover.
    pub seed: u64,
}

impl Album {
    /// What a search matches: "artist name year".
    pub fn search(&self) -> String {
        format!("{} {} {}", self.artist, self.name, self.year).to_lowercase()
    }

    /// The second line under the cover.
    pub fn sub(&self) -> String {
        format!("{} · {}", self.artist, self.year)
    }
}

/// A fake song of the queue.
#[derive(Clone)]
pub struct Song {
    pub title: String,
    pub secs: f64,
}

/// Thirty-six albums: six artists with six titles each.
pub fn albums() -> Vec<Album> {
    let artists = ["Massive Attack", "Portishead", "Boards of Canada", "Aphex Twin", "Burial", "Autechre"];
    let titles = ["Mezzanine", "Dummy", "Geogaddi", "Untrue", "Amber", "Tri Repetae"];
    (0..36)
        .map(|i| Album {
            name: format!("{} {}", titles[(i * 5 + i / 6) % 6], if i % 7 == 6 { "(Deluxe)" } else { "" }).trim().into(),
            artist: artists[i / 6].into(),
            year: (1991 + (i * 7) % 30).to_string(),
            seed: i as u64 * 2654435761 + 7,
        })
        .collect()
}

/// A queue of ten songs, one with a very long title.
pub fn songs() -> Vec<Song> {
    let titles = [
        "Angel",
        "Risingson",
        "Teardrop",
        "Inertia Creeps",
        "Exchange",
        "Dissolved Girl",
        "Man Next Door",
        "Black Milk",
        "Mezzanine (extended mix with a title too long for any sensible column, to see how it is cut)",
        "Group Four",
    ];
    titles.iter().enumerate().map(|(i, t)| Song { title: t.to_string(), secs: 190.0 + i as f64 * 23.0 }).collect()
}

/// A cover made of the album's seed: two colours and a diagonal blend, as a texture. Kept in `cache`.
pub fn cover(ctx: &Context, cache: &mut HashMap<u64, TextureHandle>, seed: u64) -> TextureHandle {
    cache
        .entry(seed)
        .or_insert_with(|| {
            let hue = |s: u64| {
                let h = (s % 360) as f32 / 360.0;
                egui::ecolor::Hsva::new(h, 0.45, 0.55, 1.0).into()
            };
            let (a, b): (Color32, Color32) = (hue(seed), hue(seed / 7 + 120));
            const N: usize = 48;
            let pixels = (0..N * N).map(|p| a.lerp_to_gamma(b, ((p % N) + (p / N)) as f32 / (2 * N) as f32)).collect();
            let image = ColorImage::new([N, N], pixels);
            ctx.load_texture(format!("cover-{seed}"), image, TextureOptions::LINEAR)
        })
        .clone()
}

/// An app's icon made of `seed`: a disc on nothing, so that a specimen shows what is behind it. Kept in `cache`.
pub fn icon(ctx: &Context, cache: &mut HashMap<u64, TextureHandle>, seed: u64) -> TextureHandle {
    cache
        .entry(seed)
        .or_insert_with(|| {
            let color: Color32 = egui::ecolor::Hsva::new((seed % 9) as f32 / 9.0, 0.6, 0.8, 1.0).into();
            const N: usize = 64;
            let inside = |p: usize| {
                let (x, y) = ((p % N) as f32 - 31.5, (p / N) as f32 - 31.5);
                x * x + y * y <= 32.0 * 32.0
            };
            let pixels = (0..N * N).map(|p| if inside(p) { color } else { Color32::TRANSPARENT }).collect();
            ctx.load_texture(format!("icon-{seed}"), ColorImage::new([N, N], pixels), TextureOptions::LINEAR)
        })
        .clone()
}
