//! Icons: the freedesktop icon theme lookup (the specification's directory matching, `Inherits`, `hicolor`, and
//! `pixmaps`), and decoding of what it finds: PNG and SVG.

use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
};

/// The kinds of directory in `index.theme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Fixed,
    Scalable,
    Threshold,
}

#[derive(Clone, Debug)]
struct Dir {
    path: String,
    size: u32,
    min: u32,
    max: u32,
    threshold: u32,
    kind: Kind,
}

impl Dir {
    /// How far this directory's sizes are from `size` (the specification's `DirectorySizeDistance`).
    fn distance(&self, size: u32) -> u32 {
        match self.kind {
            Kind::Fixed => self.size.abs_diff(size),
            Kind::Scalable => {
                if size < self.min {
                    self.min - size
                } else {
                    size.saturating_sub(self.max)
                }
            }
            Kind::Threshold => {
                let (low, high) = (self.size.saturating_sub(self.threshold), self.size + self.threshold);
                if size < low { low - size } else { size.saturating_sub(high) }
            }
        }
    }
}

#[derive(Debug, Default)]
struct Theme {
    inherits: Vec<String>,
    dirs: Vec<Dir>,
}

/// Reads an `index.theme`: the directories and what the theme inherits from.
fn parse_theme(text: &str) -> Theme {
    let mut sections: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
    let mut current = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
        } else if let Some((key, value)) = line.split_once('=') {
            sections.entry(current).or_default().insert(key.trim(), value.trim());
        }
    }
    let empty = HashMap::new();
    let main = sections.get("Icon Theme").unwrap_or(&empty);
    let list = |key: &str| -> Vec<String> {
        main.get(key).map(|v| v.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default()
    };
    let inherits = list("Inherits");
    let dirs = list("Directories")
        .into_iter()
        .chain(list("ScaledDirectories"))
        .filter_map(|path: String| {
            let s = sections.get(path.as_str())?;
            let number = |key: &str| s.get(key).and_then(|v| v.parse::<u32>().ok());
            let size = number("Size")?;
            let kind = match s.get("Type").copied() {
                Some("Fixed") => Kind::Fixed,
                Some("Scalable") => Kind::Scalable,
                _ => Kind::Threshold,
            };
            Some(Dir {
                path,
                size,
                min: number("MinSize").unwrap_or(size),
                max: number("MaxSize").unwrap_or(size),
                threshold: number("Threshold").unwrap_or(2),
                kind,
            })
        })
        .collect();
    Theme { inherits, dirs }
}

/// The icon theme named in GTK's settings, if any.
fn configured_theme() -> Option<String> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    ["gtk-3.0", "gtk-4.0"].iter().find_map(|dir| {
        let text = fs::read_to_string(config.join(dir).join("settings.ini")).ok()?;
        text.lines().find_map(|l| Some(l.strip_prefix("gtk-icon-theme-name")?.split_once('=')?.1.trim().to_string()))
    })
}

fn base_dirs() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let data_home =
        env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home.clone().map(|h| h.join(".local/share")));
    let data_dirs = env::var("XDG_DATA_DIRS").unwrap_or_default();
    let data_dirs = if data_dirs.is_empty() { "/usr/local/share:/usr/share".to_string() } else { data_dirs };
    home.map(|h| h.join(".icons"))
        .into_iter()
        .chain(data_home.map(|d| d.join("icons")))
        .chain(data_dirs.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("icons")))
        .collect()
}

/// Finds icon files by name.
pub struct Lookup {
    bases: Vec<PathBuf>,
    /// The themes to look in, the configured one first, then what it inherits, then `hicolor`.
    chain: Vec<(String, Theme)>,
    pixmaps: PathBuf,
}

impl Lookup {
    pub fn new() -> Self {
        let first = env::var("HUB_ICON_THEME").ok().or_else(configured_theme).unwrap_or_else(|| "hicolor".to_string());
        Self::with(base_dirs(), &first, "/usr/share/pixmaps".into())
    }

    fn with(bases: Vec<PathBuf>, first: &str, pixmaps: PathBuf) -> Self {
        let mut chain: Vec<(String, Theme)> = Vec::new();
        let mut queue = vec![first.to_string()];
        while !queue.is_empty() {
            let name = queue.remove(0);
            if chain.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let theme = bases
                .iter()
                .find_map(|b| fs::read_to_string(b.join(&name).join("index.theme")).ok())
                .map(|t| parse_theme(&t))
                .unwrap_or_default();
            queue.extend(theme.inherits.clone());
            chain.push((name, theme));
            if queue.is_empty() && !chain.iter().any(|(n, _)| n == "hicolor") {
                queue.push("hicolor".to_string());
            }
        }
        Self { bases, chain, pixmaps }
    }

    /// The file of the icon `name` for about `size` pixels. An absolute path is the icon itself.
    pub fn find(&self, name: &str, size: u32) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        if name.starts_with('/') {
            return Path::new(name).is_file().then(|| name.into());
        }
        for (theme, info) in &self.chain {
            let mut best: Option<(u32, PathBuf)> = None;
            for base in &self.bases {
                for dir in &info.dirs {
                    let distance = dir.distance(size);
                    if best.as_ref().is_some_and(|(d, _)| *d <= distance) {
                        continue;
                    }
                    // PNG before SVG, as the specification lists them.
                    let found = ["png", "svg"]
                        .iter()
                        .map(|ext| base.join(theme).join(&dir.path).join(format!("{name}.{ext}")))
                        .find(|p| p.is_file());
                    if let Some(path) = found {
                        best = Some((distance, path));
                    }
                }
            }
            if let Some((_, path)) = best {
                return Some(path);
            }
        }
        ["png", "svg"].iter().map(|ext| self.pixmaps.join(format!("{name}.{ext}"))).find(|p| p.is_file())
    }
}

/// A decoded picture: RGBA, premultiplied.
pub struct Picture {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// Any application's icon.
pub const GENERIC: &str = "application-x-executable";

/// The picture of the first of `names` whose icon is there and shows something.
pub fn first(lookup: &Lookup, names: &[&str], px: u32) -> Option<Picture> {
    let shows = |picture: &Picture| picture.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    names.iter().find_map(|name| load(&lookup.find(name, px)?, px).filter(shows))
}

/// Reads a PNG or an SVG (rendered to fit `px` pixels).
pub fn load(path: &Path, px: u32) -> Option<Picture> {
    let data = fs::read(path).ok()?;
    match path.extension()?.to_str()? {
        "png" => decode_png(&data),
        "svg" => render_svg(&data, px),
        _ => None,
    }
}

fn decode_png(data: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let bytes = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity(w * h * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(bytes),
        png::ColorType::Rgb => {
            bytes.as_chunks::<3>().0.iter().for_each(|p| rgba.extend_from_slice(&[p[0], p[1], p[2], 255]))
        }
        png::ColorType::GrayscaleAlpha => {
            bytes.as_chunks::<2>().0.iter().for_each(|p| rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]))
        }
        png::ColorType::Grayscale => bytes.iter().for_each(|&g| rgba.extend_from_slice(&[g, g, g, 255])),
        png::ColorType::Indexed => return None,
    }
    // egui wants premultiplied alpha.
    for p in rgba.as_chunks_mut::<4>().0.iter_mut() {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    Some(Picture { size: [w, h], rgba })
}

fn render_svg(data: &[u8], px: u32) -> Option<Picture> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = (px as f32 / w).min(px as f32 / h);
    let (dx, dy) = ((px as f32 - w * scale) / 2.0, (px as f32 - h * scale) / 2.0);
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(Picture { size: [px as usize; 2], rgba: pixmap.take() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = "[Icon Theme]\nName=T\nInherits=base\nDirectories=16x16/apps,48x48/apps,scalable/apps\n\n\
        [16x16/apps]\nSize=16\nType=Fixed\n\n[48x48/apps]\nSize=48\nType=Fixed\n\n\
        [scalable/apps]\nSize=48\nMinSize=8\nMaxSize=512\nType=Scalable\n";

    #[test]
    fn index_theme_gives_directories_and_parents() {
        let theme = parse_theme(INDEX);
        assert_eq!(theme.inherits, vec!["base"]);
        assert_eq!(theme.dirs.len(), 3);
        assert_eq!(theme.dirs[0].distance(32), 16);
        assert_eq!(theme.dirs[1].distance(32), 16);
        assert_eq!(theme.dirs[2].distance(32), 0);
        assert_eq!(theme.dirs[2].distance(1000), 488);
    }

    #[test]
    fn the_closest_directory_and_the_parent_theme_are_searched() {
        let root = std::env::temp_dir().join(format!("hub-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (dir, file) in [("t/16x16/apps", "a.png"), ("t/48x48/apps", "a.png"), ("base/48x48/apps", "b.svg")] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(file), "").unwrap();
        }
        fs::write(root.join("t/index.theme"), INDEX).unwrap();
        fs::write(root.join("base/index.theme"), INDEX.replace("Inherits=base", "")).unwrap();
        let lookup = Lookup::with(vec![root.clone()], "t", root.join("pixmaps"));
        assert_eq!(lookup.find("a", 40), Some(root.join("t/48x48/apps/a.png")));
        assert_eq!(lookup.find("a", 16), Some(root.join("t/16x16/apps/a.png")));
        assert_eq!(lookup.find("b", 32), Some(root.join("base/48x48/apps/b.svg")));
        assert_eq!(lookup.find("missing", 32), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_icon_that_shows_nothing_gives_way_to_the_next() {
        let root = std::env::temp_dir().join(format!("hub-icons-blank-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let svg = |body| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">{body}</svg>"#);
        fs::write(root.join("blank.svg"), svg("")).unwrap();
        fs::write(root.join("broken.svg"), "not a picture").unwrap();
        fs::write(root.join("red.svg"), svg(r#"<rect width="4" height="4" fill="red"/>"#)).unwrap();
        let lookup = Lookup::with(Vec::new(), "none", root.clone());
        let picture = first(&lookup, &["", "blank", "broken", "red"], 4).unwrap();
        assert_eq!(&picture.rgba[..4], &[255, 0, 0, 255]);
        assert!(first(&lookup, &["blank", "missing"], 4).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_svg_is_rendered_to_the_size_asked() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="red"/></svg>"#;
        let picture = render_svg(svg, 8).unwrap();
        assert_eq!(picture.size, [8, 8]);
        assert_eq!(&picture.rgba[..4], &[255, 0, 0, 255]);
    }
}
