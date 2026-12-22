//! The picture between the splash and the desktop.
//!
//! Plymouth draws three shapes on a dark ground (`system/plymouth`). Evo's
//! first frame is that picture again, pixel for pixel, and stays up while the
//! shell loads. When the shell has painted, the shapes draw together, faster
//! and faster, into a drop; the drop opens over the whole screen, and what is
//! inside it is the desktop, live, coming into focus. A shutdown is the same
//! run backwards.
//!
//! **The first 580 ms belong to the start-up sound.** Flow opens with twelve
//! clicks between 0 and 600 ms and its chord blooms at 580 ms
//! (`sounds/README.md`). Each click nudges a shape, and the drop opens with
//! the chord. The shell is never held back for the sound: this is how long
//! the gather takes with or without it.
//!
//! This module is the pure part (what is drawn at time `t`) and the element.
//! When it happens is `shell::reveal`'s.
//!
//! # The contract with the splash
//!
//! `GROUND`, `unit`, `PITCH`, `SIZE`, `STROKE`, `pose` and `REST` are repeated
//! in `system/plymouth/render.py` and `pyxis.script`. A test here reads the
//! splash's resting image back and compares it with `coverage`, which is the
//! shader's arithmetic in Rust.

use std::{cell::RefCell, time::Duration};

use smithay::{
    backend::renderer::{
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
        gles::{GlesPixelProgram, GlesRenderer, Uniform, UniformName, UniformType},
        utils::{CommitCounter, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size},
};
use tracing::{info, warn};

use super::{curve::CubicBezier, shader::GlesAccess};
use crate::shell::busy::Shape;

/// `#101228`, Recovery's ground too.
pub const GROUND: [f32; 3] = [16.0 / 255.0, 18.0 / 255.0, 40.0 / 255.0];
/// A shape's box, the row's pitch and the outline, px at unit 1.
pub const SIZE: f64 = 28.0;
pub const PITCH: f64 = 48.0;
pub const STROKE: f64 = 2.0;
/// One loop of the shapes.
pub const PERIOD: Duration = Duration::from_millis(1800);
/// Where in its third of the loop a shape stands whole: the frame the splash
/// stops on and Evo starts from.
pub const REST: f64 = 0.28;
/// How far apart the shapes change, left to right, in thirds of the loop: all
/// at once, and the row would blink out three times a loop.
const RIPPLE: f64 = 0.1;

/// The shapes draw together; then the drop opens.
pub const GATHER: Duration = Duration::from_millis(580);
pub const OPEN: Duration = Duration::from_millis(900);
/// Reduced motion: a crossfade.
pub const FADE: Duration = Duration::from_millis(150);

/// Flow's clicks (`promo/promo.config.json`), s.
const CLICKS: [f64; 12] = [0.0, 0.09, 0.17, 0.24, 0.3, 0.35, 0.4, 0.44, 0.48, 0.52, 0.56, 0.6];
/// Half the drop's side as it closes, px at unit 1.
const DROP: f64 = 23.0;
/// The drop at rest before it opens, then all of the screen by the end.
const OPEN_CURVE: CubicBezier = CubicBezier::new(0.5, 0.0, 0.12, 1.0);

/// Physical px per design px: whole numbers, so nothing is resampled. The
/// splash uses the same rule.
pub fn unit(screen: Size<i32, Physical>) -> f64 {
    ((screen.w.min(screen.h) as f64 / 1000.0 + 0.6) as i32).clamp(1, 3) as f64
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// One shape this frame. `x` is from the screen's centre, px at unit 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub shape: Shape,
    pub x: f64,
    pub alpha: f64,
    pub scale: f64,
    pub turn: f64,
}

/// What `slot` (0 the left) shows at `phase` of the loop: each shape comes up
/// to size, stands, then turns and shrinks away as the next one replaces it.
/// The window controls' busy spinner (`shell::busy::morph`), slower and with
/// its arrivals softened, since here they are looked at.
pub fn pose(slot: usize, phase: f64) -> Piece {
    let slot = slot.min(2);
    let ripple = RIPPLE * (1.0 - slot as f64);
    let k = (phase + ((2 - slot) as f64 + ripple) / 3.0).rem_euclid(1.0) * 3.0;
    let shape = match k as usize {
        0 => Shape::Circle,
        1 => Shape::Square,
        _ => Shape::Triangle,
    };
    let u = k.fract();
    let (alpha, scale, turn) = if u < 0.16 {
        let t = smooth(u / 0.16);
        (t, 0.7 + 0.3 * t, 0.0)
    } else if u < 0.40 {
        (1.0, 1.0, 0.0)
    } else if u < 0.84 {
        let t = smooth((u - 0.40) / 0.44);
        (1.0, 1.0 - 0.2 * t, -12.0 * t)
    } else {
        let t = smooth((u - 0.84) / 0.16);
        (1.0 - t, 0.8 - 0.1 * t, -12.0 - 8.0 * t)
    };
    Piece { shape, x: (slot as f64 - 1.0) * PITCH, alpha, scale, turn }
}

/// The loop's phase `waited` after the resting frame.
pub fn phase(waited: Duration) -> f64 {
    (REST / 3.0 + waited.as_secs_f64() / PERIOD.as_secs_f64()).rem_euclid(1.0)
}

/// Everything the shader is told, px at unit 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub pieces: [Piece; 3],
    /// 0: three shapes. 1: one body of their mixed colours.
    pub merge: f64,
    /// 0: that body. 1: the drop, in white light.
    pub drop: f64,
    /// 0: the drop closed. 1: it is the screen.
    pub open: f64,
    /// The light the closed drop is filled with, going as it opens.
    pub fill: f64,
    /// The whole picture's opacity (the crossfade).
    pub alpha: f64,
}

impl Look {
    /// Waiting: the shapes on the ground.
    pub fn hold(phase: f64) -> Self {
        Self {
            pieces: std::array::from_fn(|slot| pose(slot, phase)),
            merge: 0.0,
            drop: 0.0,
            open: 0.0,
            fill: 1.0,
            alpha: 1.0,
        }
    }

    /// `t` seconds into the reveal, from shapes that were at `phase`.
    /// `clicks`: whether the shapes answer the sound (not on the way back).
    pub fn at(phase: f64, t: f64, clicks: bool) -> Self {
        let mut look = Self::hold(phase);
        let g = (t / GATHER.as_secs_f64()).clamp(0.0, 1.0);
        // Whichever moment of the loop this began on, they stand whole first.
        let whole = smooth(t / 0.16);
        // Slow, then all at once: the clicks' own rhythm.
        let near = 1.0 - g.powf(2.4);
        for (slot, piece) in look.pieces.iter_mut().enumerate() {
            piece.alpha += (1.0 - piece.alpha) * whole;
            piece.scale += (1.0 - piece.scale) * whole;
            piece.turn *= 1.0 - whole;
            piece.x *= near;
            if clicks {
                let kick: f64 = CLICKS
                    .iter()
                    .enumerate()
                    .filter(|(i, at)| i % 3 == slot && t >= **at)
                    .map(|(_, at)| (-(t - at) / 0.07).exp())
                    .sum();
                piece.scale += 0.12 * kick.min(1.0) * whole;
            }
        }
        // They begin to run together as they touch.
        look.merge = smooth((g - 0.62) / 0.24);
        look.drop = smooth((g - 0.78) / 0.22);
        let o = ((t - GATHER.as_secs_f64()) / OPEN.as_secs_f64()).clamp(0.0, 1.0);
        look.open = OPEN_CURVE.ease(o);
        look.fill = 1.0 - smooth(o / 0.4);
        look
    }

    /// Whether anything but the row's own box is drawn.
    pub fn spreads(&self) -> bool {
        self.merge > 0.0 || self.open > 0.0 || self.alpha < 1.0
    }
}

/// The whole reveal, s.
pub fn total() -> f64 {
    (GATHER + OPEN).as_secs_f64()
}

/// Coordinates are physical px from the screen's centre. Each shape's
/// distance is worked out in the control's own 14 px box (`ssd.rs`
/// `shape_sdf`), then scaled up.
pub(super) const REVEAL_SHADER: &str = concat!(r#"
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 v_coords;
uniform float alpha;
uniform vec2 size;
uniform vec2 origin;
uniform vec2 screen;
uniform float unit;
uniform vec3 ground;
uniform vec4 piece0;
uniform vec4 piece1;
uniform vec4 piece2;
uniform vec3 kinds;
uniform float merge;
uniform float drop_;
uniform float open;
uniform float fill;
uniform float half_drop;
uniform float stroke;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
"#, crate::radii_glsl!(), r#"
float seg(vec2 p, vec2 a, vec2 b) {
    vec2 e = b - a;
    vec2 v = p - a;
    return length(v - e * clamp(dot(v, e) / dot(e, e), 0.0, 1.0));
}

float shape(float kind, vec2 p) {
    if (kind < 0.5) return length(p) - 7.0;
    if (kind < 1.5) {
        vec2 q = abs(p) - vec2(5.5);
        return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 1.5;
    }
    vec2 a = vec2(-7.0, -5.75);
    vec2 b = vec2(7.0, -5.75);
    vec2 c = vec2(0.0, 5.75);
    float d = min(seg(p, a, b), min(seg(p, b, c), seg(p, c, a)));
    vec2 e1 = c - b;
    vec2 e2 = a - c;
    bool inside = p.y >= -5.75
        && e1.x * (p.y - b.y) - e1.y * (p.x - b.x) >= 0.0
        && e2.x * (p.y - c.y) - e2.y * (p.x - c.x) >= 0.0;
    return inside ? -d : d;
}

vec3 fill_of(float kind) {
    if (kind < 0.5) return vec3(1.0, 0.290196, 0.290196);
    if (kind < 1.5) return vec3(0.411765, 0.803922, 1.0);
    return vec3(1.0, 0.721569, 0.050980);
}

vec3 line_of(float kind) {
    if (kind < 0.5) return vec3(0.631373, 0.172549, 0.172549);
    if (kind < 1.5) return vec3(0.2, 0.392157, 0.486275);
    return vec3(0.364706, 0.262745, 0.019608);
}

// piece: x (px), alpha, scale, turn (radians).
float dist(vec4 piece, float kind, vec2 p) {
    float k = piece.z * unit * 2.0;
    vec2 q = p - vec2(piece.x, 0.0);
    float s = sin(-piece.w);
    float c = cos(-piece.w);
    return shape(kind, vec2(q.x * c - q.y * s, q.x * s + q.y * c) / k) * k;
}

vec3 paint(vec3 under, vec4 piece, float kind, float d) {
    under = mix(under, fill_of(kind), clamp(0.5 - d, 0.0, 1.0) * piece.y);
    float w = stroke * unit * max(piece.z, 0.6) * 0.5;
    return mix(under, line_of(kind), clamp(w + 0.5 - abs(d), 0.0, 1.0) * piece.y);
}

void main() {
    vec2 p = v_coords * size + origin;
    vec3 color = ground;
    float cover = 1.0;
    const vec3 light = vec3(0.90, 0.96, 1.0);

    if (merge < 1.0) {
        vec3 apart = paint(ground, piece0, kinds.x, dist(piece0, kinds.x, p));
        apart = paint(apart, piece1, kinds.y, dist(piece1, kinds.y, p));
        apart = paint(apart, piece2, kinds.z, dist(piece2, kinds.z, p));
        color = apart;
    }
    if (merge > 0.0) {
        // One body: a soft minimum of the three, coloured by whichever is
        // nearest, then the drop.
        float r = 9.0 * unit;
        vec3 d = vec3(dist(piece0, kinds.x, p), dist(piece1, kinds.y, p), dist(piece2, kinds.z, p));
        float least = min(d.x, min(d.y, d.z));
        vec3 w = exp(-(d - vec3(least)) / r);
        float sum = w.x + w.y + w.z;
        float body = least - r * log(sum) * merge;
        vec3 mixed = (fill_of(kinds.x) * w.x + fill_of(kinds.y) * w.y + fill_of(kinds.z) * w.z) / sum;

        // Round but for the top right, from a drop to the whole screen.
        vec2 h = mix(vec2(half_drop * unit), screen * 0.5, open);
        float round_ = min(h.x, h.y) * (1.0 - open);
        vec4 radii = vec4(round_, round_ * 0.2, round_, round_);
        float d_drop = rbox4(p, h, radii);
        float dd = mix(body, d_drop, drop_);
        mixed = mix(mixed, light, drop_);

        float inside = clamp(0.5 - dd, 0.0, 1.0);
        // Its light on the ground around it.
        float reach = (14.0 + 90.0 * open) * unit;
        float glow = drop_ * (1.0 - open) * 0.45 * exp(-max(dd, 0.0) / reach);
        vec3 outside = ground + light * vec3(0.45, 0.75, 1.0) * glow;
        // A rim that goes as the edge nears the screen's.
        float rim = drop_ * (1.0 - open) * clamp(1.5 * unit + 0.5 - abs(dd + 1.5 * unit), 0.0, 1.0);

        float filled = max(fill, rim);
        // Premultiplied: inside, only `filled` of the picture is ours and the
        // rest is the desktop under it.
        float a = mix(1.0, filled, inside);
        vec3 one = outside * (1.0 - inside) + mixed * inside * filled;
        color = mix(color, one, merge);
        cover = mix(1.0, a, merge);
    }

    vec4 result = vec4(color, cover) * alpha;
#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        result = vec4(0.0, 0.2, 0.0, 0.2) + result * 0.8;
#endif
    gl_FragColor = result;
}
"#);

struct RevealProgram(Option<GlesPixelProgram>);

fn compile(gles: &mut GlesRenderer) -> Option<GlesPixelProgram> {
    use UniformType::{_1f, _2f, _3f, _4f};
    let uniforms = [
        ("size", _2f),
        ("origin", _2f),
        ("screen", _2f),
        ("unit", _1f),
        ("ground", _3f),
        ("piece0", _4f),
        ("piece1", _4f),
        ("piece2", _4f),
        ("kinds", _3f),
        ("merge", _1f),
        ("drop_", _1f),
        ("open", _1f),
        ("fill", _1f),
        ("half_drop", _1f),
        ("stroke", _1f),
    ]
    .map(|(name, kind)| UniformName::new(name, kind));
    match gles.compile_custom_pixel_shader(REVEAL_SHADER, &uniforms) {
        Ok(program) => {
            info!("reveal shader compiled");
            Some(program)
        }
        Err(err) => {
            warn!("reveal shader failed to compile, the desktop will just appear: {err}");
            None
        }
    }
}

/// The program, compiled on first use; `None` with no GLES or after a failed
/// compile (not retried).
pub fn program<R: GlesAccess>(renderer: &mut R) -> Option<GlesPixelProgram> {
    let gles = renderer.gles_renderer()?;
    if let Some(state) = gles.egl_context().user_data().get::<RevealProgram>() {
        return state.0.clone();
    }
    let program = compile(gles);
    gles.egl_context().user_data().insert_if_missing(|| RevealProgram(program.clone()));
    program
}

#[derive(Default)]
struct Track {
    row: Option<Id>,
    ground: Option<Id>,
    commit: CommitCounter,
}

thread_local! {
    static TRACK: RefCell<Track> = RefCell::default();
}

/// This frame's elements, front to back. While the shapes only wait, the
/// moving part is a small box of its own over a ground that never changes, so
/// a slow machine is not repainting the screen while it loads the shell.
pub fn elements(program: &GlesPixelProgram, look: &Look, screen: Size<i32, Physical>) -> Vec<RevealElement> {
    let unit = unit(screen);
    TRACK.with(|track| {
        let mut track = track.borrow_mut();
        track.commit.increment();
        let whole = Rectangle::from_size(screen);
        let moving = RevealElement {
            program: program.clone(),
            id: track.row.get_or_insert_with(Id::new).clone(),
            commit: track.commit,
            area: whole,
            screen,
            unit,
            look: *look,
        };
        if look.spreads() {
            return vec![moving];
        }
        let (w, h) = ((200.0 * unit) as i32, (64.0 * unit) as i32);
        let area = Rectangle::new(Point::from((screen.w / 2 - w / 2, screen.h / 2 - h / 2)), (w, h).into());
        let ground = RevealElement {
            id: track.ground.get_or_insert_with(Id::new).clone(),
            commit: CommitCounter::default(),
            look: Look { pieces: look.pieces.map(|p| Piece { alpha: 0.0, ..p }), ..*look },
            ..moving.clone()
        };
        vec![RevealElement { area, ..moving }, ground]
    })
}

#[derive(Clone)]
pub struct RevealElement {
    program: GlesPixelProgram,
    id: Id,
    commit: CommitCounter,
    area: Rectangle<i32, Physical>,
    screen: Size<i32, Physical>,
    unit: f64,
    look: Look,
}

impl std::fmt::Debug for RevealElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RevealElement").field("area", &self.area).field("look", &self.look).finish()
    }
}

impl Element for RevealElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(Size::from((self.area.size.w as f64, self.area.size.h as f64)))
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.area
    }

    /// Never, though the ground hides everything: a window reported as hidden
    /// gets a frame callback once a second, and the shell loading underneath
    /// would crawl.
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

fn kind_of(shape: Shape) -> f32 {
    match shape {
        Shape::Circle => 0.0,
        Shape::Square => 1.0,
        Shape::Triangle => 2.0,
    }
}

impl<R: GlesAccess> RenderElement<R> for RevealElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        // The centre is a whole pixel, as the splash's is.
        let centre = (self.screen.w / 2, self.screen.h / 2);
        let look = &self.look;
        let piece = |p: &Piece| {
            ((p.x * self.unit) as f32, p.alpha as f32, p.scale.max(0.05) as f32, p.turn.to_radians() as f32)
        };
        let kinds = look.pieces.map(|p| kind_of(p.shape));
        let uniforms = [
            Uniform::new("size", (dst.size.w as f32, dst.size.h as f32)),
            Uniform::new("origin", ((self.area.loc.x - centre.0) as f32, (self.area.loc.y - centre.1) as f32)),
            Uniform::new("screen", (self.screen.w as f32 + 2.0, self.screen.h as f32 + 2.0)),
            Uniform::new("unit", self.unit as f32),
            Uniform::new("ground", (GROUND[0], GROUND[1], GROUND[2])),
            Uniform::new("piece0", piece(&look.pieces[0])),
            Uniform::new("piece1", piece(&look.pieces[1])),
            Uniform::new("piece2", piece(&look.pieces[2])),
            Uniform::new("kinds", (kinds[0], kinds[1], kinds[2])),
            Uniform::new("merge", look.merge as f32),
            Uniform::new("drop_", look.drop as f32),
            Uniform::new("open", look.open as f32),
            Uniform::new("fill", look.fill as f32),
            Uniform::new("half_drop", DROP as f32),
            Uniform::new("stroke", STROKE as f32),
        ];
        let mut result = Ok(());
        R::with_gles_frame(frame, &mut |gles| {
            result = gles.render_pixel_shader_to(
                &self.program,
                src,
                dst,
                Size::from((dst.size.w, dst.size.h)),
                Some(damage),
                look.alpha as f32,
                &uniforms,
            );
        });
        result.map_err(R::gles_error)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::identity;

    /// The shader's `paint` for the resting row over the ground, 0..255.
    fn coverage(unit: f64, x: f64, y: f64) -> [f64; 3] {
        let mut out = GROUND.map(|c| c as f64);
        for slot in 0..3 {
            let p = pose(slot, REST / 3.0);
            let k = p.scale * unit * 2.0;
            let d = crate::shell::ssd::control_distance(p.shape, ((x - p.x * unit) / k, y / k)) * k;
            let (fill, line) = match p.shape {
                Shape::Circle => (identity::SPINNER_RED, identity::SPINNER_RED_OUTLINE),
                Shape::Square => (identity::SPINNER_BLUE, identity::SPINNER_BLUE_OUTLINE),
                Shape::Triangle => (identity::SPINNER_YELLOW, identity::SPINNER_YELLOW_OUTLINE),
            };
            for (colour, a) in [
                (fill, (0.5 - d).clamp(0.0, 1.0)),
                (line, (STROKE * unit / 2.0 + 0.5 - d.abs()).clamp(0.0, 1.0)),
            ] {
                for i in 0..3 {
                    out[i] += (colour[i] as f64 / 255.0 - out[i]) * a;
                }
            }
        }
        out.map(|c| c * 255.0)
    }

    #[test]
    fn the_splash_rests_on_the_picture_evo_starts_from() {
        for unit in 1..=3u32 {
            let path = format!("{}/../system/plymouth/pyxis/rest-{unit}.png", env!("CARGO_MANIFEST_DIR"));
            let png = image::open(&path).expect("system/plymouth/render.py writes it").to_rgba8();
            let (w, h) = png.dimensions();
            let mut worst: f64 = 0.0;
            for (x, y, px) in png.enumerate_pixels() {
                let a = px[3] as f64 / 255.0;
                let want = coverage(
                    unit as f64,
                    x as f64 + 0.5 - w as f64 / 2.0,
                    y as f64 + 0.5 - h as f64 / 2.0,
                );
                for i in 0..3 {
                    let drawn = px[i] as f64 * a + GROUND[i] as f64 * 255.0 * (1.0 - a);
                    worst = worst.max((drawn - want[i]).abs());
                }
            }
            assert!(worst < 2.0, "unit {unit}: {worst} levels apart");
        }
    }

    #[test]
    fn the_splash_script_uses_the_same_ground_and_size_rule() {
        let script = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../system/plymouth/pyxis/pyxis.script"
        ))
        .unwrap();
        for line in ["ground.r = 16 / 255;", "ground.g = 18 / 255;", "ground.b = 40 / 255;", "short / 1000 + 0.6"] {
            assert!(script.contains(line), "{line}");
        }
        assert_eq!(unit((1280, 800).into()), 1.0);
        assert_eq!(unit((1920, 1080).into()), 1.0);
        assert_eq!(unit((2560, 1600).into()), 2.0);
        assert_eq!(unit((3840, 2160).into()), 2.0);
        assert_eq!(unit((5120, 2880).into()), 3.0);
    }

    #[test]
    fn it_starts_from_the_resting_row() {
        let rest = Look::hold(phase(Duration::ZERO));
        for (slot, p) in rest.pieces.iter().enumerate() {
            assert_eq!((p.alpha, p.scale, p.turn), (1.0, 1.0, 0.0));
            assert_eq!(p.x, (slot as f64 - 1.0) * PITCH);
        }
        assert_eq!(rest.pieces.map(|p| p.shape), [Shape::Triangle, Shape::Square, Shape::Circle]);
        assert!(!rest.spreads());
        let first = Look::at(phase(Duration::ZERO), 0.0, true);
        assert_eq!(first, rest, "no jump on the first frame of the gather");
    }

    #[test]
    fn it_gathers_then_opens_with_the_chord() {
        let ph = phase(Duration::from_millis(700));
        let shut = Look::at(ph, GATHER.as_secs_f64(), true);
        assert!(shut.pieces.iter().all(|p| p.x.abs() < 1e-9 && p.alpha == 1.0));
        assert_eq!((shut.merge, shut.drop, shut.open, shut.fill), (1.0, 1.0, 0.0, 1.0));
        let end = Look::at(ph, total(), true);
        assert_eq!((end.open, end.fill), (1.0, 0.0), "nothing of it is left");
    }

    #[test]
    fn nothing_jumps_from_one_frame_to_the_next() {
        for start in 0..12 {
            let ph = start as f64 / 12.0;
            let mut last = Look::at(ph, 0.0, false);
            let held = Look::hold(ph);
            for (a, b) in last.pieces.iter().zip(held.pieces.iter()) {
                assert_eq!(a, b);
            }
            let steps = (total() * 240.0) as usize;
            for i in 1..=steps {
                let look = Look::at(ph, i as f64 / 240.0, false);
                assert!((look.open - last.open).abs() < 0.03);
                assert!((look.fill - last.fill).abs() < 0.03);
                assert!((look.merge - last.merge).abs() < 0.06);
                assert!((look.drop - last.drop).abs() < 0.06);
                assert!(look.open >= last.open, "the drop only opens");
                for (a, b) in look.pieces.iter().zip(last.pieces.iter()) {
                    assert!((a.x - b.x).abs() < 1.0, "{} -> {}", b.x, a.x);
                    assert!((a.scale - b.scale).abs() < 0.03);
                }
                last = look;
            }
        }
    }

    #[test]
    fn the_row_never_blinks_out() {
        for i in 0..900 {
            let seen: f64 = (0..3).map(|slot| pose(slot, i as f64 / 900.0).alpha).sum();
            assert!(seen > 1.0, "{i}: {seen}");
        }
    }
}
