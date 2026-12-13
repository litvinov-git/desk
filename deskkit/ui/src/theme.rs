//! The look every app of the desktop shares: a dark palette, square corners, the desktop's own fonts and the spacing
//! of the widgets. An app calls `install(ctx, &Theme::desk())` once, before the first frame; `file` loads a theme
//! from a TOML file and reloads it when the file changes.

use egui::Color32;
use fastframe_ui::{BaseColors, Colors, Look, Shape, Size, Theme as FfTheme};
use serde::{Deserialize, Serialize};

/// Colours written as `"#rrggbb"` in a theme file.
mod hex {
    use egui::Color32;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes a colour as `#rrggbb`.
    pub fn serialize<S: Serializer>(color: &Color32, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b()))
    }

    /// Reads `#rrggbb` (or `rrggbb`).
    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Color32, D::Error> {
        let text = String::deserialize(input)?;
        let digits = text.trim().trim_start_matches('#');
        let value = (digits.len() == 6).then(|| u32::from_str_radix(digits, 16).ok()).flatten();
        let value = value.ok_or_else(|| serde::de::Error::custom(format!("`{text}` is not a colour like #1a2b3c")))?;
        Ok(Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
    }
}

/// The colours of the look. Every field is what FastFrame's `BaseColors` calls the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    /// The window's background, behind the panels.
    #[serde(with = "hex")]
    pub window: Color32,
    /// The background of panels.
    #[serde(with = "hex")]
    pub panel: Color32,
    /// Raised things: inputs, buttons at rest.
    #[serde(with = "hex")]
    pub surface: Color32,
    /// A surface under the pointer or the highlight.
    #[serde(with = "hex")]
    pub surface_hover: Color32,
    /// A surface being pressed.
    #[serde(with = "hex")]
    pub surface_active: Color32,
    /// Borders and separators.
    #[serde(with = "hex")]
    pub outline: Color32,
    /// The main text.
    #[serde(with = "hex")]
    pub text: Color32,
    /// Dimmer text: hints, captions.
    #[serde(with = "hex")]
    pub secondary: Color32,
    /// The accent (here as light as the text) and its hover.
    #[serde(with = "hex")]
    pub accent: Color32,
    /// The accent under the pointer.
    #[serde(with = "hex")]
    pub accent_hover: Color32,
    /// Text on top of the accent.
    #[serde(with = "hex")]
    pub on_accent: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Self::desk()
    }
}

impl Palette {
    /// The desktop's dark palette.
    pub fn desk() -> Self {
        let rgb = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        Self {
            window: rgb(0x0a0a0b),
            panel: rgb(0x111113),
            surface: rgb(0x18181b),
            surface_hover: rgb(0x232327),
            surface_active: rgb(0x2d2d32),
            outline: rgb(0x2a2a2f),
            text: rgb(0xe4e4e7),
            secondary: rgb(0x8b8b94),
            accent: rgb(0xe4e4e7),
            accent_hover: rgb(0xffffff),
            on_accent: rgb(0x0a0a0b),
        }
    }

    /// FastFrame's colours for it: what the palette does not name comes from FastFrame's neutral dark one.
    fn base(&self) -> BaseColors {
        BaseColors {
            window: self.window,
            panel: self.panel,
            surface: self.surface,
            surface_hover: self.surface_hover,
            surface_active: self.surface_active,
            outline: self.outline,
            text: self.text,
            secondary: self.secondary,
            accent: self.accent,
            accent_hover: self.accent_hover,
            on_accent: self.on_accent,
            ..BaseColors::neutral(true)
        }
    }
}

/// The spacing and type scale of the widgets, which the fonts' size (the body size) scales.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Metrics {
    /// The height of a key guide's line, in points.
    pub line_h: f32,
    /// The space between a key guide's entries, in points.
    pub gap: f32,
    /// A list row's height, as a multiple of its text size.
    pub row: f32,
    /// The size of a title, as a multiple of the body size.
    pub title: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self { line_h: 28.0, gap: 20.0, row: 2.0, title: 1.2 }
    }
}

/// A look: its name, its palette, its corner radius and its metrics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// The name FastFrame knows the look by.
    pub name: String,
    /// The colours.
    pub palette: Palette,
    /// The corner radius of every control, in points (0 is square).
    pub radius: f32,
    /// The spacing and type scale.
    pub metrics: Metrics,
}

impl Default for Theme {
    fn default() -> Self {
        Self::desk()
    }
}

impl Theme {
    /// The desktop's look: the dark palette, square corners.
    pub fn desk() -> Self {
        Self { name: "desk".into(), palette: Palette::desk(), radius: 0.0, metrics: Metrics::default() }
    }
}

/// The metrics of the theme installed on `ctx` (the defaults before any is installed).
pub fn metrics(ctx: &egui::Context) -> Metrics {
    ctx.data(|d| d.get_temp(egui::Id::unique("deskkit-metrics"))).unwrap_or_default()
}

/// The hub's own colours: a black ground and quiet greys, with no accent. Not part of the theme file.
pub mod quiet {
    use egui::Color32;

    /// Behind everything.
    pub const GROUND: Color32 = Color32::BLACK;
    /// Values and names.
    pub const INK: Color32 = Color32::from_rgb(0xdc, 0xdc, 0xe0);
    /// Labels, details and glyphs beside them.
    pub const DIM: Color32 = Color32::from_rgb(0x77, 0x77, 0x7f);
    /// The time.
    pub const BRIGHT: Color32 = Color32::WHITE;
    /// The lit part of a bar, a graph's line.
    pub const FILL: Color32 = Color32::from_rgb(0xa9, 0xa9, 0xb1);
    /// The unlit part of a bar.
    pub const TRACK: Color32 = Color32::from_rgb(0x1d, 0x1d, 0x21);
    /// The outlines of the processors' figure.
    pub const EDGE: Color32 = Color32::from_rgb(0x34, 0x34, 0x3a);
    /// Behind the highlighted application.
    pub const PLATE: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1f);
}

/// The hub's font, bundled (OFL, `assets/Figtree-LICENSE.txt`): one variable face for all its weights.
const FIGTREE: &[u8] = include_bytes!("../assets/Figtree.ttf");

/// A weight of the hub's font, as a font family. On a context without `install` it is the interface font.
pub fn figtree(ctx: &egui::Context, weight: u16) -> egui::FontFamily {
    let family = egui::FontFamily::Name(format!("figtree-{weight}").into());
    let installed = ctx.fonts(|f| f.definitions().families.contains_key(&family));
    if installed { family } else { egui::FontFamily::Proportional }
}

/// Adds the families `figtree` names, each with the interface font's fallbacks behind it.
fn add_figtree(fonts: &mut egui::FontDefinitions) {
    for weight in [400u16, 500, 600] {
        let name = format!("figtree-{weight}");
        let mut data = egui::FontData::from_static(FIGTREE);
        data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", f32::from(weight))]);
        fonts.font_data.insert(name.clone(), data.into());
        let mut chain = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        chain.insert(0, name.clone());
        fonts.families.insert(egui::FontFamily::Name(name.into()), chain);
    }
}

/// Sets the fonts and the look on the egui context. Call it once, before the first frame.
pub fn install(ctx: &egui::Context, theme: &Theme) {
    // Platform UI font + installed fallbacks (CJK, Arabic, ...), rendered with the desktop's hinting and antialiasing.
    let rendering = fastframe_text::detect();
    let mut fonts = fastframe_fonts::FontSetup::default().definitions();
    add_figtree(&mut fonts);
    rendering.apply_to(&mut fonts);
    ctx.set_fonts(fonts);
    apply(ctx, theme);
    // After the look has set the visuals, for both themes.
    ctx.all_styles_mut(|style| rendering.apply_to_visuals(&mut style.visuals));
}

/// Applies a theme to a context that has had `install`: the colours, the shape and the metrics, but not the fonts. This
/// is how a theme is changed while the app runs.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("deskkit-metrics"), theme.metrics.clone()));
    let colors = Colors::from_base(&theme.name, true, &theme.palette.base());
    let ff_theme = FfTheme::uniform(&theme.name, colors);
    let mut shape = Shape { radius: theme.radius, radius_lg: theme.radius, ..Shape::default() };
    // FastFrame's inputs type in the body size, like the rest of the text.
    shape.controls.text_sizes[Size::Medium] = egui::TextStyle::Body.resolve(&ctx.style_of(egui::Theme::Dark)).size;
    fastframe_ui::set_look(ctx, Look::new(&theme.name, shape).with_theme(ff_theme).egui_visuals(true));
    ctx.set_theme(egui::Theme::Dark);
    ctx.request_repaint();
}
