//! Rounded window corners (`Config::corner_radius`): two small shaders, one that clips what a window draws and one
//! that draws its border as a rounded ring.

use std::cell::RefCell;

use smithay::{
    backend::renderer::{
        Color32F,
        element::{
            Id, Kind, RenderElement, UnderlyingStorage, surface::WaylandSurfaceRenderElement,
            utils::CropRenderElement,
        },
        gles::{
            GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, Uniform,
            UniformName, UniformType, element::PixelShaderElement,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    desktop::Window,
    utils::{
        Buffer, Logical, Physical, Point, Rectangle, Scale, Transform, user_data::UserDataMap,
    },
};

/// The distance from a point to the edge of a rounded rectangle, negative inside, and how much of the pixel there is
/// inside.
const SHAPE: &str = "
float coverage(vec2 point, vec2 size, float radius) {
    vec2 q = abs(point - size * 0.5) - size * 0.5 + radius;
    float distance = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    return clamp(0.5 - distance, 0.0, 1.0);
}
";

/// Smithay's texture shader, cut to the rounded rectangle `area` (x, y, width, height in the framebuffer).
const CLIP: &str = "#version 100
//_DEFINES_
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec4 area;
uniform float radius;
//_SHAPE_
void main() {
    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0) * alpha;
#else
    color = color * alpha;
#endif
    color *= coverage(gl_FragCoord.xy - area.xy, area.zw, radius);
#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif
    gl_FragColor = color;
}
";

/// The ring `width` wide along the inside of the element.
const RING: &str = "
precision highp float;
uniform float alpha;
uniform vec2 size;
varying vec2 v_coords;
uniform vec4 color;
uniform float radius;
uniform float width;
//_SHAPE_
void main() {
    vec2 point = v_coords * size;
    float inside = coverage(point - width, size - 2.0 * width, max(radius - width, 0.0));
    gl_FragColor = color * alpha * clamp(coverage(point, size, radius) - inside, 0.0, 1.0);
}
";

#[derive(Clone)]
pub struct Programs {
    clip: GlesTexProgram,
    ring: GlesPixelProgram,
}

impl Programs {
    pub fn compile(renderer: &mut GlesRenderer) -> Result<Self, GlesError> {
        let clip = renderer.compile_custom_texture_shader(
            CLIP.replace("//_SHAPE_", SHAPE),
            &[
                UniformName::new("area", UniformType::_4f),
                UniformName::new("radius", UniformType::_1f),
            ],
        )?;
        let ring = renderer.compile_custom_pixel_shader(
            RING.replace("//_SHAPE_", SHAPE),
            &[
                UniformName::new("color", UniformType::_4f),
                UniformName::new("radius", UniformType::_1f),
                UniformName::new("width", UniformType::_1f),
            ],
        )?;
        Ok(Self { clip, ring })
    }
}

/// A window's border element and what it was made for, kept on the window so that it is damaged only on change.
type Kept = RefCell<
    Option<(
        (Rectangle<i32, Logical>, Color32F, i32, i32),
        PixelShaderElement,
    )>,
>;

impl Programs {
    /// The rounded border of a window that covers `area`.
    pub fn border(
        &self,
        window: &Window,
        area: Rectangle<i32, Logical>,
        color: Color32F,
        width: i32,
        radius: i32,
    ) -> PixelShaderElement {
        let wanted = (area, color, width, radius);
        let uniforms = || {
            let color = [color.r(), color.g(), color.b(), color.a()];
            vec![
                Uniform::new("color", color),
                Uniform::new("radius", radius as f32),
                Uniform::new("width", width as f32),
            ]
        };
        let mut kept = window.user_data().get_or_insert(Kept::default).borrow_mut();
        let (made_for, element) = kept.get_or_insert_with(|| {
            let shader = self.ring.clone();
            let element =
                PixelShaderElement::new(shader, area, None, 1.0, uniforms(), Kind::Unspecified);
            (wanted, element)
        });
        if *made_for != wanted {
            element.resize(area, None);
            element.update_uniforms(uniforms());
            *made_for = wanted;
        }
        element.clone()
    }
}

/// Part of a window's content, cut to the rounded rectangle `area`.
pub struct Rounded {
    inner: CropRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
    area: Rectangle<i32, Physical>,
    radius: i32,
    program: GlesTexProgram,
}

impl Rounded {
    pub fn new(
        inner: CropRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
        area: Rectangle<i32, Physical>,
        radius: i32,
        programs: &Programs,
    ) -> Self {
        let program = programs.clip.clone();
        Self {
            inner,
            area,
            radius,
            program,
        }
    }
}

impl smithay::backend::renderer::element::Element for Rounded {
    fn id(&self) -> &Id {
        self.inner.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }

    /// Without the corners, so that what is behind them is drawn.
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        let origin = self.inner.geometry(scale).loc;
        let Rectangle { loc, size } = self.area;
        let r = self.radius;
        let (right, bottom) = (size.w - r, size.h - r);
        let corners = [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .map(|(x, y)| Rectangle::new(loc + Point::from((x, y)) - origin, (r, r).into()));
        self.inner
            .opaque_regions(scale)
            .iter()
            .flat_map(|region| region.subtract_rects(corners))
            .collect()
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

/// Where a rectangle of the output is in the framebuffer, as `gl_FragCoord` counts, whatever the output's transform.
fn in_framebuffer(frame: &GlesFrame<'_, '_>, area: Rectangle<i32, Physical>) -> [f32; 4] {
    use smithay::backend::renderer::Frame as _;

    let size = frame.output_size();
    // The frame's size is the turned one; the viewport is not.
    let viewport = match frame.transformation() {
        Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270 => {
            (size.h as f32, size.w as f32)
        }
        _ => (size.w as f32, size.h as f32),
    };
    // Column major, as given to GL.
    let m = frame.projection();
    let at = |x: i32, y: i32| {
        let (x, y) = (x as f32, y as f32);
        (
            (m[0] * x + m[3] * y + m[6] + 1.0) * 0.5 * viewport.0,
            (m[1] * x + m[4] * y + m[7] + 1.0) * 0.5 * viewport.1,
        )
    };
    let a = at(area.loc.x, area.loc.y);
    let b = at(area.loc.x + area.size.w, area.loc.y + area.size.h);
    [
        a.0.min(b.0),
        a.1.min(b.1),
        (a.0 - b.0).abs(),
        (a.1 - b.1).abs(),
    ]
}

impl RenderElement<GlesRenderer> for Rounded {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let uniforms = vec![
            Uniform::new("area", in_framebuffer(frame, self.area)),
            Uniform::new("radius", self.radius as f32),
        ];
        frame.override_default_tex_program(self.program.clone(), uniforms);
        let drawn = self
            .inner
            .draw(frame, src, dst, damage, opaque_regions, cache);
        frame.clear_tex_program_override();
        drawn
    }

    /// Not on a plane of its own: it would be shown unclipped.
    fn underlying_storage(&self, _: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        None
    }
}
