//! The picture between the splash and the desktop: Pyxis's boot animation.
//!
//! The animation is `promo/pyxis_boot_animation.mp4`, drawn to the start-up
//! sound by `promo/export_video.py`'s `render_flow_layer`. [`film`] is that
//! function line for line:
//!
//! - **0 to 580 ms, Flow's twelve clicks.** A shape arrives on each of the
//!   first three. Every click turns the three a twelfth of the way round and
//!   draws them in, faster and faster, to one point.
//! - **580 ms, the chord.** The point is a light, and the shapes come out of
//!   it into a row, under two rings and six motes.
//! - **From 1 s** they float, and the wordmark comes up.
//!
//! `scripts/boot-film-golden.py` runs the original and writes its numbers
//! down; a test here holds `film` to them. Change the original first.
//!
//! What is only here is the two ends. Plymouth draws a small row of the same
//! shapes on the same black ground (`system/plymouth`), Evo's first frame is
//! that row again, pixel for pixel, and it stays up while the shell loads.
//! When the shell has painted, the row goes (`LEAD_IN`) and the film starts.
//! At `CURTAIN` one more ring opens from the same point with the live desktop
//! inside it, while the chord rings on. Going down is that ring closing, and
//! the shapes drawing back into the splash's row.
//!
//! This module is the pure part (what is drawn at time `t`) and the elements.
//! When it happens is `shell::reveal`'s.
//!
//! # The contract with the splash
//!
//! `GROUND`, `unit`, `PITCH`, `SIZE`, `STROKE`, `pose` and `REST` are repeated
//! in `system/plymouth/render.py` and `pyxis.script`. A test here reads the
//! splash's resting image back and compares it with `coverage`, which is the
//! shader's arithmetic in Rust.

use std::{cell::RefCell, sync::OnceLock, time::Duration};

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};

use smithay::{
    backend::{allocator::Fourcc, renderer::{
        element::{
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            Element, Id, Kind, RenderElement, UnderlyingStorage,
        },
        gles::{GlesPixelProgram, GlesRenderer, Uniform, UniformName, UniformType},
        utils::{CommitCounter, OpaqueRegions},
        ImportMem, Renderer,
    }},
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size, Transform},
};
use tracing::{info, warn};

use super::{curve::CubicBezier, shader::GlesAccess};
use crate::shell::busy::Shape;

/// Black, as the firmware leaves the screen and as the film was drawn.
pub const GROUND: [f32; 3] = [0.0; 3];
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

/// The splash's row goes before the first click.
pub const LEAD_IN: Duration = Duration::from_millis(240);
/// When in the film the desktop starts to open: the wordmark has been whole
/// for a beat (it lands at 1.85 s).
pub const CURTAIN: Duration = Duration::from_millis(2000);
pub const OPEN: Duration = Duration::from_millis(900);
/// Going down: the row the ring leaves draws back into the splash's.
pub const SETTLE: Duration = Duration::from_millis(450);
/// Reduced motion: a crossfade.
pub const FADE: Duration = Duration::from_millis(150);

/// Flow's clicks and its chord (`promo/promo.config.json`), s.
const CLICKS: [f64; 12] = [0.0, 0.09, 0.17, 0.24, 0.3, 0.35, 0.4, 0.44, 0.48, 0.52, 0.56, 0.6];
const BLOOM: f64 = 0.58;
/// The desktop's ring leaves the point softly and lands softly.
const OPEN_CURVE: CubicBezier = CubicBezier::new(0.45, 0.0, 0.2, 1.0);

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

fn out_cubic(x: f64) -> f64 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

fn in_out_cubic(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

fn out_quint(x: f64) -> f64 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(5)
}

/// Physical px per px of the film, which is 1920 by 1080: the whole of it, as
/// large as the screen shows it. Everything in it is drawn from its geometry,
/// so this need not be a whole number.
fn film_unit(screen: Size<i32, Physical>) -> f64 {
    (screen.w as f64 / 1920.0).min(screen.h as f64 / 1080.0)
}

/// The film's box for a shape, its px.
const SHAPE: f64 = 88.0;

/// Something round that is only an opacity and a scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    pub alpha: f64,
    pub scale: f64,
}

/// One of the three shapes, with what surrounds it. The film's own
/// px, from the screen's centre, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot {
    pub x: f64,
    pub y: f64,
    pub sx: f64,
    pub sy: f64,
    pub turn: f64,
    pub alpha: f64,
    pub halo: Light,
    pub ripple: Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mote {
    pub x: f64,
    pub y: f64,
    pub light: Light,
}

/// One frame of the film. Shapes: triangle, square, circle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Film {
    pub slots: [Slot; 3],
    pub core: Light,
    pub pad: Light,
    pub rings: [Light; 2],
    pub motes: [Mote; 6],
    /// How far the point has risen, to make room for the wordmark.
    pub lift: f64,
    pub word: f64,
    pub word_y: f64,
}

/// The film at `t` s, at `fade` of its light.
pub fn film(t: f64, fade: f64) -> Film {
    let t = t.max(0.0);
    let bt = (t - BLOOM).max(0.0);
    let mut out = Film::default();

    let step = 360.0 / CLICKS.len() as f64;
    let ratchet: f64 = CLICKS.iter().filter(|c| t >= **c).map(|c| step * out_cubic((t - c) / 0.052)).sum();
    let orbit = 76.0 * 1.28 * (1.0 - in_out_cubic(ratchet / 360.0 / 0.94));
    let merge_in = smooth((t - 0.4) / 0.18);
    let emerge = smooth((t - BLOOM) / 0.16);
    let hump = |x: f64| (x.clamp(0.0, 1.0) * std::f64::consts::PI).sin();
    let core_dip = hump((t - 0.5) / 0.2);
    let unfurl = out_quint((t - 0.6) / 0.66);
    let stretch = hump((t - 0.6) / 0.48);
    let breath = hump(bt / 0.72) * 0.08;
    let lift = -32.0 * smooth(bt / 0.7);
    out.lift = lift;
    let (rhodes, pad) = if bt > 0.0 {
        ((bt / 0.12).min(1.0) * (-bt / 1.45).exp(), smooth(bt / 0.6) * (-(bt - 0.35).max(0.0) / 1.85).exp())
    } else {
        (0.0, 0.0)
    };
    let float = smooth((t - 0.8) / 0.58);

    if (0.48..=0.94).contains(&t) {
        out.core = if t <= 0.62 {
            let k = smooth((t - 0.48) / 0.14);
            Light { alpha: k * fade, scale: 0.25 + 1.1 * k }
        } else {
            let k = smooth((t - 0.62) / 0.3);
            Light { alpha: (1.0 - k) * fade, scale: 1.35 + 0.6 * k }
        };
    }

    for (s, slot) in out.slots.iter_mut().enumerate() {
        let angle = ([-150.0, -30.0, 90.0][s] + ratchet).to_radians();
        let (ox, oy) = (angle.cos() * orbit, angle.sin() * orbit);
        if t < CLICKS[s] {
            continue;
        }
        let levels = [0.0, 0.44, 0.66, 0.85, 1.0];
        let (mut base, mut knock, mut since, mut spin) = (0.0, 0.0, 0.0, 0.0);
        for k in 0..4 {
            let i = s + k * 3;
            let dt = t - CLICKS[i];
            if dt < 0.0 {
                break;
            }
            base = levels[k] + (levels[k + 1] - levels[k]) * smooth(dt / 0.026);
            knock += (dt / 0.006).min(1.0) * (-dt / 0.056).exp() * (0.55 + i as f64 / CLICKS.len() as f64 * 0.45);
            since = dt;
            if s == 1 {
                spin += 22.5 * out_cubic(dt / 0.055);
            }
        }
        let knock = f64::min(1.25, knock);
        if s == 0 {
            spin = -6.0 * knock * (1.0 - unfurl);
        }
        if bt > 0.0 {
            base += (1.0 - base) * smooth(bt / 0.24);
        }
        slot.alpha = (base * (1.0 - 0.42 * core_dip * (1.0 - emerge * 0.5)) * fade).clamp(0.0, 1.0);

        let rad_x = angle.cos() * 15.0 * knock * (1.0 - unfurl) * (1.0 - merge_in * 0.5);
        let rad_y = (angle.sin() * 15.0 * (1.0 - unfurl) - 11.0 * unfurl) * knock;
        let (freq, phase) = ([1.85, 1.62, 1.74][s], [0.0, 1.85, 3.7][s]);
        slot.x = ox + ((s as f64 - 1.0) * 136.0 - ox) * unfurl + rad_x;
        slot.y = oy + (lift - oy) * unfurl + rad_y + float * (t * freq + phase).sin() * 9.5;
        slot.turn = spin + float * (t * freq * 0.8 + phase).sin() * if s == 1 { 1.8 } else { -1.4 };
        let scale = (0.84 + 0.16 * unfurl - 0.16 * core_dip + breath + 0.2 * knock + 0.05 * pad) * (0.95 + 0.05 * fade);
        slot.sx = scale * (1.0 + 0.24 * stretch);
        slot.sy = scale * (1.0 - 0.14 * stretch);

        slot.halo = Light {
            alpha: ((knock * 0.8 + rhodes * 0.36 + pad * 0.34) * fade).clamp(0.0, 1.0),
            scale: 0.72 + 0.36 * knock + 0.4 * pad,
        };
        if since <= 0.24 {
            let p = since / 0.24;
            slot.ripple = Light { alpha: rise(p, 0.18) * 0.78 * fade, scale: 0.45 + 1.15 * out_cubic(p) };
        }
    }

    if bt > 0.0 {
        out.pad = Light {
            alpha: (pad * 0.92 * fade).clamp(0.0, 1.0),
            scale: 0.78 + 0.44 * smooth(bt / 0.75) - 0.1 * smooth((bt - 1.2) / 2.6),
        };
        let p = bt / 2.07;
        if p <= 1.0 {
            out.rings[0] = Light { alpha: rise(p, 0.18) * 0.62 * fade, scale: 0.25 + 2.7 * out_cubic(p) };
        }
        let p = (bt - 0.11) / 2.21;
        if p > 0.0 && p <= 1.0 {
            out.rings[1] = Light { alpha: rise(p, 0.2) * 0.42 * fade, scale: 0.2 + 3.25 * out_cubic(p) };
        }
        for (m, mote) in out.motes.iter_mut().enumerate() {
            let p = (bt - m as f64 * 0.045) / 2.25;
            if p > 0.0 && p <= 1.0 {
                let pan = m as f64 / 5.0 * 2.0 - 1.0;
                let side = if m % 2 == 0 { -1.0 } else { 1.0 };
                let arc = (p * std::f64::consts::PI).sin();
                *mote = Mote {
                    x: pan * (108.0 + 166.0 * out_cubic(p)),
                    y: lift + side * (22.0 + 48.0 * arc) - 18.0 * p,
                    light: Light { alpha: rise(p, 0.22) * 0.85 * fade, scale: 0.7 + 0.85 * arc },
                };
            }
        }
    }
    let wt = (t - 1.0).max(0.0);
    out.word = smooth(wt / 0.85) * 0.92 * fade;
    out.word_y = 112.0 - 16.0 * out_cubic(wt / 0.95);
    out
}

/// Up over the first `by` of a run, then away.
fn rise(p: f64, by: f64) -> f64 {
    ((p / by).min(1.0) * std::f64::consts::FRAC_PI_2).sin() * (1.0 - p)
}

/// What is drawn over the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The splash's row.
    pub pieces: [Piece; 3],
    pub film: Option<Film>,
    /// 0: the ground hides the desktop. 1: the ring has passed the corners.
    pub open: f64,
    /// The whole picture's opacity (the crossfade).
    pub alpha: f64,
    /// The computer maker's logo above the row (`anim::firmware`), where there
    /// is one: the row stands lower for it.
    pub logo: f64,
}

impl Look {
    /// Waiting: the splash's row on the ground.
    pub fn hold(phase: f64) -> Self {
        Self { pieces: std::array::from_fn(|slot| pose(slot, phase)), film: None, open: 0.0, alpha: 1.0, logo: 0.0 }
    }

    /// The row that was at `phase`, going.
    fn leaving(phase: f64, t: f64) -> Self {
        let mut look = Self::hold(phase);
        let k = smooth(t / LEAD_IN.as_secs_f64());
        for piece in &mut look.pieces {
            piece.alpha *= 1.0 - k;
            piece.scale *= 1.0 - 0.3 * k;
        }
        look
    }

    /// `t` s into the film, `None` of the row left.
    fn playing(t: f64) -> Self {
        let past = t - CURTAIN.as_secs_f64();
        Self {
            pieces: Self::hold(0.0).pieces.map(|p| Piece { alpha: 0.0, ..p }),
            // The film's own way out, 0.7 s, under the desktop's ring.
            film: Some(film(t, 1.0 - smooth(past / 0.7))),
            open: OPEN_CURVE.ease((past / OPEN.as_secs_f64()).clamp(0.0, 1.0)),
            alpha: 1.0,
            logo: 0.0,
        }
    }

    /// Starting up, `t` s from the row that was at `phase`. The maker's logo
    /// goes with the row.
    pub fn opening(phase: f64, t: f64) -> Self {
        let lead = LEAD_IN.as_secs_f64();
        if t < lead {
            Self { logo: 1.0 - smooth(t / lead), ..Self::leaving(phase, t) }
        } else {
            Self::playing(t - lead)
        }
    }

    /// Back from a shutdown that did not happen: only the ring.
    pub fn returning(phase: f64, t: f64) -> Self {
        let lead = LEAD_IN.as_secs_f64();
        if t < lead {
            return Self::leaving(phase, t);
        }
        let mut look = Self::playing(CURTAIN.as_secs_f64() + t - lead);
        look.film = Some(Film { lift: look.film.map_or(0.0, |f| f.lift), ..Film::default() });
        look
    }

    /// Going down: the ring closes on the film's row, which draws back into
    /// the splash's, on this screen.
    pub fn closing(t: f64, screen: Size<i32, Physical>) -> Self {
        let open = OPEN.as_secs_f64();
        let mut look = Self::playing(CURTAIN.as_secs_f64() + (open - t).max(0.0));
        let k = ((t - open) / SETTLE.as_secs_f64()).clamp(0.0, 1.0);
        let near = smooth(k);
        if let Some(film) = &mut look.film {
            // The splash's px in the film's, and its circle's size.
            let px = unit(screen) / film_unit(screen);
            let small = SIZE / 44.0 * 64.0 / SHAPE * px;
            for (s, slot) in film.slots.iter_mut().enumerate() {
                let to = |from: f64, to: f64| from + (to - from) * near;
                slot.x = to(slot.x, (s as f64 - 1.0) * PITCH * px);
                slot.y = to(slot.y, 0.0);
                slot.turn = to(slot.turn, 0.0);
                slot.sx = to(slot.sx, small);
                slot.sy = to(slot.sy, small);
                slot.halo.alpha *= 1.0 - near;
                slot.ripple.alpha *= 1.0 - near;
            }
            film.pad.alpha *= 1.0 - near;
            film.word *= 1.0 - smooth(k / 0.6);
            for light in film.rings.iter_mut().chain(film.motes.iter_mut().map(|m| &mut m.light)) {
                light.alpha *= 1.0 - near;
            }
        }
        // The splash's own drawing of them goes over the film's, then the
        // film's goes.
        let rest = Self::hold(phase(Duration::ZERO)).pieces;
        look.pieces = rest.map(|p| Piece { alpha: smooth((k - 0.7) / 0.3), ..p });
        if k >= 1.0 {
            look.film = None;
        }
        look
    }
}

/// From the row to the desktop, s.
pub fn opening_secs() -> f64 {
    (LEAD_IN + CURTAIN + OPEN).as_secs_f64()
}

pub fn returning_secs() -> f64 {
    (LEAD_IN + OPEN).as_secs_f64()
}

pub fn closing_secs() -> f64 {
    (OPEN + SETTLE).as_secs_f64()
}

const HEAD: &str = r#"
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 v_coords;
uniform float alpha;
uniform vec2 size;
uniform vec2 origin;
uniform float unit;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

float seg(vec2 p, vec2 a, vec2 b) {
    vec2 e = b - a;
    vec2 v = p - a;
    return length(v - e * clamp(dot(v, e) / dot(e, e), 0.0, 1.0));
}

float box(vec2 p, float half_, float r) {
    vec2 q = abs(p) - vec2(half_ - r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

// Pointing down, its top from -w to w at y0, its point at y1.
float tri(vec2 p, float w, float y0, float y1) {
    vec2 a = vec2(-w, y0);
    vec2 b = vec2(w, y0);
    vec2 c = vec2(0.0, y1);
    float d = min(seg(p, a, b), min(seg(p, b, c), seg(p, c, a)));
    vec2 e1 = c - b;
    vec2 e2 = a - c;
    bool inside = p.y >= y0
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

void over(inout vec4 under, vec3 color, float a) {
    under = under * (1.0 - a) + vec4(color, 1.0) * a;
}
"#;

const TAIL: &str = r#"
    vec4 result = out_ * alpha;
#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        result = vec4(0.0, 0.2, 0.0, 0.2) + result * 0.8;
#endif
    gl_FragColor = result;
}
"#;

/// The splash's row, in physical px from the screen's centre. Each shape's
/// distance is worked out in the control's own 14 px box (`ssd.rs`
/// `shape_sdf`), then scaled up.
const ROW: &str = r#"
uniform vec4 ground;
uniform vec4 piece0;
uniform vec4 piece1;
uniform vec4 piece2;
uniform vec3 kinds;
uniform float stroke;

// piece: x (px), alpha, scale, turn (radians).
void paint(inout vec4 under, vec4 piece, float kind, vec2 p) {
    if (piece.y <= 0.0) return;
    float k = piece.z * unit * 2.0;
    vec2 q = p - vec2(piece.x, 0.0);
    float s = sin(-piece.w);
    float c = cos(-piece.w);
    q = vec2(q.x * c - q.y * s, q.x * s + q.y * c) / k;
    float d = (kind < 0.5 ? length(q) - 7.0 : kind < 1.5 ? box(q, 7.0, 1.5) : tri(q, 7.0, -5.75, 5.75)) * k;
    over(under, fill_of(kind), clamp(0.5 - d, 0.0, 1.0) * piece.y);
    float w = stroke * unit * max(piece.z, 0.6) * 0.5;
    over(under, line_of(kind), clamp(w + 0.5 - abs(d), 0.0, 1.0) * piece.y);
}

void main() {
    vec2 p = v_coords * size + origin;
    vec4 out_ = ground;
    paint(out_, piece0, kinds.x, p);
    paint(out_, piece1, kinds.y, p);
    paint(out_, piece2, kinds.z, p);
"#;

/// The film, in its own px. The sizes and gradients are `export_video.py`'s
/// sprites, back to front as it lays them.
const FILM: &str = r#"
uniform vec2 screen;
uniform vec3 ground;
uniform float open;
uniform float lift;
uniform vec4 place0;
uniform vec4 place1;
uniform vec4 place2;
uniform vec4 turn0;
uniform vec4 turn1;
uniform vec4 turn2;
uniform vec3 ripple_scale;
uniform vec3 ripple_alpha;
uniform vec2 pad;
uniform vec2 core;
uniform vec4 rings;
uniform vec4 mote0;
uniform vec4 mote1;
uniform vec4 mote2;
uniform vec4 mote3;
uniform vec4 mote4;
uniform vec4 mote5;

// Radial stops at 0 and `s`, the last of them nothing. Mixed as they are, not
// premultiplied: that is how the sprites were made.
vec4 ramp(float u, vec4 s, vec4 a, vec4 b, vec4 c, vec4 d) {
    vec4 v = mix(a, b, clamp(u / s.x, 0.0, 1.0));
    v = mix(v, c, clamp((u - s.x) / (s.y - s.x), 0.0, 1.0));
    v = mix(v, d, clamp((u - s.y) / (s.z - s.y), 0.0, 1.0));
    return mix(v, vec4(0.0), clamp((u - s.z) / (s.w - s.z), 0.0, 1.0));
}

// A circle's line, its outside edge at `r`, `w` wide.
float hoop(float d, float r, float w) {
    return clamp((w * 0.5 - abs(d - r + w * 0.5)) * unit + 0.5, 0.0, 1.0);
}

void mote(inout vec4 under, vec2 p, vec4 m, vec3 c) {
    if (m.z <= 0.0) return;
    float u = length(p - m.xy) / (14.0 * m.w);
    float a = mix(1.0, 0.745, clamp(u / 0.28, 0.0, 1.0));
    a = mix(a, 0.196, clamp((u - 0.28) / 0.37, 0.0, 1.0));
    over(under, c, a * (1.0 - clamp((u - 0.65) / 0.33, 0.0, 1.0)) * m.z);
}

// place: x, y, scale x, scale y. turn: radians, opacity, halo opacity, halo
// scale.
void slot(inout vec4 under, vec2 p, vec4 place, vec4 turn, float ra, float rs, float kind) {
    if (turn.y <= 0.0) return;
    vec2 q = p - place.xy;
    float far = length(q);
    vec3 color = fill_of(kind);
    if (turn.z > 0.0) {
        float lit = kind > 0.5 && kind < 1.5 ? 0.015686 : 0.0;
        float a = ramp(far / (140.0 * turn.w), vec4(0.26, 0.54, 0.76, 0.98), vec4(0.541176 + lit),
            vec4(0.290196 + lit), vec4(0.109804 + lit * 0.5), vec4(0.031373)).a;
        over(under, color, a * turn.z);
    }
    if (ra > 0.0) over(under, color, hoop(far, 78.0 * rs, 2.0 * rs) * ra);
    float s = sin(-turn.x);
    float c = cos(-turn.x);
    vec2 v = vec2(q.x * c - q.y * s, q.x * s + q.y * c) / place.zw / 1.375;
    float d = kind < 0.5 ? length(v) - 22.0 : kind < 1.5 ? box(v, 21.0, 6.0) : tri(v, 24.0, -18.0, 22.0);
    float px = 1.375 * sqrt(place.z * place.w) * unit;
    d *= px;
    float a = clamp(0.5 - d, 0.0, 1.0);
    vec3 paint_ = color;
    // The outline is inside the edge, but for the triangle's, which is on it.
    float at = kind > 1.5 ? abs(d) : abs(d + px);
    float line_ = clamp(px + 0.5 - at, 0.0, 1.0);
    paint_ = mix(color, line_of(kind), line_);
    over(under, paint_, max(a, kind > 1.5 ? line_ : 0.0) * turn.y);
}

float grain(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))) - 0.5; }

void main() {
    vec2 at = v_coords * size + origin;
    vec2 p = at / unit;
    vec2 q = p - vec2(0.0, lift);
    float far = length(q);

    // The desktop's ring: clear inside, soft at the edge, past the corners at 1.
    float reach = length(screen) * 0.5 / unit - lift;
    float edge = open * reach * 1.16;
    float soft = 6.0 + 0.14 * edge;
    float ground_ = open <= 0.0 ? 1.0 : smoothstep(edge - soft, edge, far);
    vec4 out_ = vec4(ground, 1.0) * ground_;
    if (open > 0.0)
        over(out_, vec3(0.969, 0.965, 0.949), 0.5 * (1.0 - open) * exp(-pow((far - edge) / 1.4, 2.0)) * min(open * 20.0, 1.0));

    if (pad.x > 0.0) {
        vec4 c = ramp(length(q / vec2(550.0, 410.0)) / pad.y, vec4(0.34, 0.62, 0.82, 0.98),
            vec4(1.0, 0.878431, 0.658824, 0.243137), vec4(0.509804, 0.776471, 1.0, 0.164706),
            vec4(0.411765, 0.803922, 1.0, 0.078431), vec4(0.411765, 0.803922, 1.0, 0.019608));
        over(out_, c.rgb, c.a * pad.x);
    }
    if (rings.x > 0.0)
        over(out_, vec3(0.968627, 0.964706, 0.949020), 0.862745 * rings.x * hoop(far, 157.8 * rings.y, 2.2 * rings.y));
    if (rings.z > 0.0)
        over(out_, vec3(0.411765, 0.803922, 1.0), 0.784314 * rings.z * hoop(far, 158.4 * rings.w, 1.6 * rings.w));
    mote(out_, p, mote0, vec3(1.0, 0.721569, 0.050980));
    mote(out_, p, mote1, vec3(1.0, 0.850980, 0.541176));
    mote(out_, p, mote2, vec3(0.968627, 0.964706, 0.949020));
    mote(out_, p, mote3, vec3(0.411765, 0.803922, 1.0));
    mote(out_, p, mote4, vec3(0.607843, 0.878431, 1.0));
    mote(out_, p, mote5, vec3(1.0, 0.290196, 0.290196));
    if (core.x > 0.0) {
        vec4 c = ramp(far / (90.0 * core.y), vec4(0.32, 0.64, 0.84, 0.98),
            vec4(1.0, 1.0, 1.0, 0.980392), vec4(1.0, 0.909804, 0.686275, 0.721569),
            vec4(0.411765, 0.803922, 1.0, 0.345098), vec4(1.0, 0.290196, 0.290196, 0.078431));
        over(out_, c.rgb, c.a * core.x);
    }
    slot(out_, p, place0, turn0, ripple_alpha.x, ripple_scale.x, 2.0);
    slot(out_, p, place1, turn1, ripple_alpha.y, ripple_scale.y, 1.0);
    slot(out_, p, place2, turn2, ripple_alpha.z, ripple_scale.z, 0.0);
    // The pad's light on black is a few levels deep: without this it bands.
    out_.rgb = clamp(out_.rgb + grain(at) / 255.0 * ground_, 0.0, out_.a);
"#;

#[derive(Clone)]
pub struct Programs {
    row: GlesPixelProgram,
    film: GlesPixelProgram,
}

struct RevealProgram(Option<Programs>);

pub(super) fn row_shader() -> String {
    [HEAD, ROW, TAIL].concat()
}

pub(super) fn film_shader() -> String {
    [HEAD, FILM, TAIL].concat()
}

fn compile(gles: &mut GlesRenderer) -> Option<Programs> {
    use UniformType::{_1f, _2f, _3f, _4f};
    let names = |list: &[(&'static str, UniformType)]| -> Vec<UniformName<'static>> {
        list.iter().map(|(name, kind)| UniformName::new(*name, *kind)).collect()
    };
    let row = names(&[
        ("size", _2f),
        ("origin", _2f),
        ("unit", _1f),
        ("ground", _4f),
        ("piece0", _4f),
        ("piece1", _4f),
        ("piece2", _4f),
        ("kinds", _3f),
        ("stroke", _1f),
    ]);
    let film = names(&[
        ("size", _2f),
        ("origin", _2f),
        ("unit", _1f),
        ("screen", _2f),
        ("ground", _3f),
        ("open", _1f),
        ("lift", _1f),
        ("place0", _4f),
        ("place1", _4f),
        ("place2", _4f),
        ("turn0", _4f),
        ("turn1", _4f),
        ("turn2", _4f),
        ("ripple_scale", _3f),
        ("ripple_alpha", _3f),
        ("pad", _2f),
        ("core", _2f),
        ("rings", _4f),
        ("mote0", _4f),
        ("mote1", _4f),
        ("mote2", _4f),
        ("mote3", _4f),
        ("mote4", _4f),
        ("mote5", _4f),
    ]);
    let made = gles
        .compile_custom_pixel_shader(row_shader(), &row)
        .and_then(|row| Ok(Programs { row, film: gles.compile_custom_pixel_shader(film_shader(), &film)? }));
    match made {
        Ok(programs) => {
            info!("reveal shader compiled");
            Some(programs)
        }
        Err(err) => {
            warn!("reveal shader failed to compile, the desktop will just appear: {err}");
            None
        }
    }
}

/// The programs, compiled on first use; `None` with no GLES or after a failed
/// compile (not retried).
pub fn program<R: GlesAccess>(renderer: &mut R) -> Option<Programs> {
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
    film: Option<Id>,
    ground: Option<Id>,
    commit: CommitCounter,
}

thread_local! {
    static TRACK: RefCell<Track> = RefCell::default();
}

/// This frame's elements, front to back. While the row only waits, the moving
/// part is a small box of its own over a ground that never changes, so a slow
/// machine is not repainting the screen while it loads the shell.
///
/// `row`: the middle of the splash's row, when the maker's logo has it
/// somewhere other than the middle of the screen. The logo goes right in front
/// of the last element.
pub fn elements(
    programs: &Programs,
    look: &Look,
    screen: Size<i32, Physical>,
    row: Option<i32>,
) -> Vec<RevealElement> {
    let unit = unit(screen);
    let middle = row.unwrap_or(screen.h / 2);
    TRACK.with(|track| {
        let mut track = track.borrow_mut();
        track.commit.increment();
        let whole = Rectangle::from_size(screen);
        let base = RevealElement {
            program: programs.row.clone(),
            id: track.row.get_or_insert_with(Id::new).clone(),
            commit: track.commit,
            area: whole,
            screen,
            unit,
            middle,
            alpha: look.alpha,
            draws: Draws::Row(look.pieces, true),
        };
        if look.film.is_none() && look.alpha < 1.0 && row.is_none() {
            return vec![base];
        }
        let (w, h) = ((200.0 * unit) as i32, (64.0 * unit) as i32);
        let area = Rectangle::new(Point::from((screen.w / 2 - w / 2, middle - h / 2)), (w, h).into());
        let under = match look.film {
            Some(film) => RevealElement {
                program: programs.film.clone(),
                id: track.film.get_or_insert_with(Id::new).clone(),
                unit: film_unit(screen),
                middle: screen.h / 2,
                draws: Draws::Film(Box::new(film), look.open),
                ..base.clone()
            },
            None => RevealElement {
                id: track.ground.get_or_insert_with(Id::new).clone(),
                commit: CommitCounter::default(),
                draws: Draws::Row(look.pieces.map(|p| Piece { alpha: 0.0, ..p }), true),
                ..base.clone()
            },
        };
        if look.pieces.iter().all(|p| p.alpha <= 0.0) {
            return vec![under];
        }
        let ground = look.film.is_none() && row.is_none();
        vec![RevealElement { area, draws: Draws::Row(look.pieces, ground), ..base }, under]
    })
}

const WORD: &str = "PYXIS";
/// How many places between two pixels the wordmark is drawn at, so that its
/// last slow pixels of travel do not tick.
const WORD_STEPS: i32 = 4;

fn word_font() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        let path = "/usr/share/fonts/truetype/lato/Lato-Light.ttf";
        let font = std::fs::read(path).ok().and_then(|bytes| FontVec::try_from_vec(bytes).ok());
        if font.is_none() {
            warn!("reveal: no {path}, so no wordmark");
        }
        font
    })
    .as_ref()
}

/// The wordmark's size in physical px and its pixels (premultiplied BGRA),
/// `step` of `WORD_STEPS` below a whole pixel, its letters in the middle.
fn draw_word(font: &FontVec, screen: Size<i32, Physical>, step: i32) -> (i32, i32, Vec<u8>) {
    let em = 34.0 * film_unit(screen);
    let per_em = font.units_per_em().unwrap_or(1000.0);
    let scale = PxScale::from((em as f32) * font.height_unscaled() / per_em);
    let face = font.as_scaled(scale);
    let track = em as f32 * 0.36;
    // Set letter by letter, unkerned; the box is the letters' own.
    let mut x = 0.0;
    let glyphs: Vec<_> = WORD
        .chars()
        .map(|c| {
            let (id, left) = (font.glyph_id(c), x);
            x += face.h_advance(id) + track;
            (id, left)
        })
        .collect();
    let edges: Vec<_> = glyphs
        .iter()
        .filter_map(|(id, left)| Some(font.outline_glyph(id.with_scale_and_position(scale, point(*left, 0.0)))?.px_bounds()))
        .collect();
    let (left, right) = (edges.first().map_or(0.0, |b| b.min.x), edges.last().map_or(x, |b| b.max.x));
    let (top, foot) = edges.iter().fold((0.0f32, 0.0f32), |(t, f), b| (t.min(b.min.y), f.max(b.max.y)));
    // An even width and height keep the centre on a pixel's edge.
    let (w, h) = (((right - left) / 2.0).ceil() as i32 * 2 + 4, (em as f32).ceil() as i32 * 2);
    let base = h as f32 / 2.0 - (top + foot) / 2.0 + step as f32 / WORD_STEPS as f32;
    let ink = [242.0, 246.0, 247.0, 255.0f32].map(|c| c * 235.0 / 255.0);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for (id, x) in glyphs {
        let x = x + (w as f32 - left - right) / 2.0;
        let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, point(x, base))) else { continue };
        let min = outline.px_bounds().min;
        outline.draw(|gx, gy, cover| {
            let (x, y) = (min.x as i32 + gx as i32, min.y as i32 + gy as i32);
            if x >= 0 && y >= 0 && x < w && y < h {
                let i = ((y * w + x) * 4) as usize;
                for (c, ink) in ink.iter().enumerate() {
                    px[i + c] = px[i + c].max((ink * cover.min(1.0)).round() as u8);
                }
            }
        });
    }
    (w, h, px)
}

/// The computer maker's logo for `look`, and the middle of the row under it.
/// `None` on a machine whose firmware left none.
pub fn logo<R>(
    renderer: &mut R,
    look: &Look,
    screen: Size<i32, Physical>,
) -> Option<(MemoryRenderBufferRenderElement<R>, i32)>
where
    R: Renderer + ImportMem,
    R::TextureId: Send + Clone + 'static,
{
    if look.logo <= 0.0 {
        return None;
    }
    let logo = LOGO.get()?;
    let (area, row) = logo.place(screen, unit(screen))?;
    let alpha = (look.logo * look.alpha) as f32;
    let at = area.loc.to_f64();
    let element =
        MemoryRenderBufferRenderElement::from_buffer(renderer, at, &logo.buffer, Some(alpha), None, None, Kind::Unspecified);
    match element {
        Ok(element) => Some((element, row)),
        Err(err) => {
            warn!("reveal: cannot draw the maker's logo: {err}");
            None
        }
    }
}

static LOGO: OnceLock<super::firmware::Logo> = OnceLock::new();

/// The splash kept the maker's logo up, so keep it too. Before the first frame.
pub fn keep_logo() {
    if let Some(logo) = super::firmware::Logo::read(std::path::Path::new(super::firmware::BGRT)) {
        info!("reveal: keeping the maker's logo, {}x{} at {},{}", logo.size.0, logo.size.1, logo.at.0, logo.at.1);
        let _ = LOGO.set(logo);
    }
}

/// The wordmark for `look`, in front of everything else of it.
pub fn wordmark<R>(renderer: &mut R, look: &Look, screen: Size<i32, Physical>) -> Option<MemoryRenderBufferRenderElement<R>>
where
    R: Renderer + ImportMem,
    R::TextureId: Send + Clone + 'static,
{
    type Drawn = Option<(Size<i32, Physical>, Vec<(i32, i32, MemoryRenderBuffer)>)>;
    thread_local! {
        static DRAWN: RefCell<Drawn> = const { RefCell::new(None) };
    }
    let film = look.film.filter(|f| f.word > 0.0)?;
    let font = word_font()?;
    DRAWN.with(|drawn| {
        let mut drawn = drawn.borrow_mut();
        if drawn.as_ref().is_none_or(|(at, _)| *at != screen) {
            let steps = (0..WORD_STEPS)
                .map(|step| {
                    let (w, h, px) = draw_word(font, screen, step);
                    let buffer =
                        MemoryRenderBuffer::from_slice(&px, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None);
                    (w, h, buffer)
                })
                .collect();
            *drawn = Some((screen, steps));
        }
        let fine = (film.word_y * film_unit(screen) * WORD_STEPS as f64).round() as i32;
        let (w, h, buffer) = &drawn.as_ref()?.1[fine.rem_euclid(WORD_STEPS) as usize];
        let at = Point::<i32, Physical>::from((
            screen.w / 2 - w / 2,
            screen.h / 2 - h / 2 + fine.div_euclid(WORD_STEPS),
        ));
        let alpha = Some((film.word * look.alpha) as f32);
        MemoryRenderBufferRenderElement::from_buffer(renderer, at.to_f64(), buffer, alpha, None, None, Kind::Unspecified).ok()
    })
}

#[derive(Clone, Debug)]
enum Draws {
    /// The splash's row, on the ground or on whatever is below.
    Row([Piece; 3], bool),
    Film(Box<Film>, f64),
}

#[derive(Clone)]
pub struct RevealElement {
    program: GlesPixelProgram,
    id: Id,
    commit: CommitCounter,
    area: Rectangle<i32, Physical>,
    screen: Size<i32, Physical>,
    unit: f64,
    /// The line the picture is centred on.
    middle: i32,
    alpha: f64,
    draws: Draws,
}

impl std::fmt::Debug for RevealElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RevealElement").field("area", &self.area).field("draws", &self.draws).finish()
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

/// What `draws` tells its shader to put in `area` of `screen`.
fn uniforms(
    draws: &Draws,
    area: Rectangle<i32, Physical>,
    screen: Size<i32, Physical>,
    middle: i32,
    unit: f64,
) -> Vec<Uniform<'static>> {
    // The centre is a whole pixel, as the splash's is.
    let centre = (screen.w / 2, middle);
    let four = |a: f64, b: f64, c: f64, d: f64| (a as f32, b as f32, c as f32, d as f32);
    let mut out = vec![
        Uniform::new("size", (area.size.w as f32, area.size.h as f32)),
        Uniform::new("origin", ((area.loc.x - centre.0) as f32, (area.loc.y - centre.1) as f32)),
        Uniform::new("unit", unit as f32),
    ];
    match draws {
        Draws::Row(pieces, ground) => {
            let on = if *ground { 1.0 } else { 0.0 };
            out.push(Uniform::new("ground", (GROUND[0] * on, GROUND[1] * on, GROUND[2] * on, on)));
            for (name, p) in ["piece0", "piece1", "piece2"].into_iter().zip(pieces) {
                out.push(Uniform::new(name, four(p.x * unit, p.alpha, p.scale.max(0.05), p.turn.to_radians())));
            }
            let kinds = pieces.map(|p| kind_of(p.shape));
            out.push(Uniform::new("kinds", (kinds[0], kinds[1], kinds[2])));
            out.push(Uniform::new("stroke", STROKE as f32));
        }
        Draws::Film(film, open) => {
            out.extend([
                Uniform::new("screen", (screen.w as f32, screen.h as f32)),
                Uniform::new("ground", (GROUND[0], GROUND[1], GROUND[2])),
                Uniform::new("open", *open as f32),
                Uniform::new("lift", film.lift as f32),
                Uniform::new("pad", (film.pad.alpha as f32, film.pad.scale as f32)),
                Uniform::new("core", (film.core.alpha as f32, film.core.scale as f32)),
                Uniform::new(
                    "rings",
                    four(film.rings[0].alpha, film.rings[0].scale, film.rings[1].alpha, film.rings[1].scale),
                ),
            ]);
            let three = |f: fn(&Slot) -> f64| {
                let [a, b, c] = [0, 1, 2].map(|i| f(&film.slots[i]) as f32);
                (a, b, c)
            };
            out.push(Uniform::new("ripple_scale", three(|s| s.ripple.scale)));
            out.push(Uniform::new("ripple_alpha", three(|s| s.ripple.alpha)));
            for (names, s) in [("place0", "turn0"), ("place1", "turn1"), ("place2", "turn2")].into_iter().zip(&film.slots) {
                out.push(Uniform::new(names.0, four(s.x, s.y, s.sx.max(0.01), s.sy.max(0.01))));
                out.push(Uniform::new(names.1, four(s.turn.to_radians(), s.alpha, s.halo.alpha, s.halo.scale.max(0.01))));
            }
            for (name, m) in ["mote0", "mote1", "mote2", "mote3", "mote4", "mote5"].into_iter().zip(&film.motes) {
                out.push(Uniform::new(name, four(m.x, m.y, m.light.alpha, m.light.scale.max(0.01))));
            }
        }
    }
    out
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
        let uniforms = uniforms(&self.draws, dst, self.screen, self.middle, self.unit);
        let mut result = Ok(());
        R::with_gles_frame(frame, &mut |gles| {
            result = gles.render_pixel_shader_to(
                &self.program,
                src,
                dst,
                Size::from((dst.size.w, dst.size.h)),
                Some(damage),
                self.alpha as f32,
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

    fn screen() -> Size<i32, Physical> {
        (1280, 800).into()
    }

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
        for line in ["ground = 0;", "short / 1000 + 0.6"] {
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
        assert_eq!(Look::opening(phase(Duration::ZERO), 0.0), Look { logo: 1.0, ..rest }, "no jump on the first frame");
        assert_eq!(Look::closing(closing_secs(), screen()), rest, "and a shutdown ends on it");
    }

    /// The film's own renderer, recorded by scripts/boot-film-golden.py. Each
    /// entry: opacity, x, y, scale x, scale y, turn. One that is missing was
    /// not drawn.
    #[test]
    fn it_is_the_boot_animation() {
        let golden: serde_json::Value = serde_json::from_str(include_str!("reveal_golden.json")).unwrap();
        for frame in golden.as_array().unwrap() {
            let t = frame["t"].as_f64().unwrap();
            let near = |what: String, got: [f64; 6]| {
                let Some(want) = frame.get(&what).and_then(|v| v.as_array()) else {
                    assert!(got[0] < 1e-6, "{what} at {t}: nothing, not {got:?}");
                    return;
                };
                for (want, got) in want.iter().map(|v| v.as_f64().unwrap()).zip(got) {
                    assert!((want - got).abs() < 0.001, "{what} at {t}: {want:?} {got:?}");
                }
            };
            let f = film(t, 1.0);
            let light = |l: Light, x: f64, y: f64| [l.alpha, x, y, l.scale, l.scale, 0.0];
            for (i, s) in f.slots.iter().enumerate() {
                near(format!("shape{i}"), [s.alpha, s.x, s.y, s.sx, s.sy, s.turn]);
                near(format!("halo{i}"), light(s.halo, s.x, s.y));
                near(format!("ripple{i}"), light(s.ripple, s.x, s.y));
            }
            for (i, m) in f.motes.iter().enumerate() {
                near(format!("mote{i}"), light(m.light, m.x, m.y));
            }
            for (i, ring) in f.rings.iter().enumerate() {
                near(format!("ring{i}"), light(*ring, 0.0, f.lift));
            }
            near("core".into(), light(f.core, 0.0, f.lift));
            if t > BLOOM {
                near("pad".into(), light(f.pad, 0.0, f.lift));
            }
            near("word".into(), [f.word, 0.0, f.word_y, 1.0, 1.0, 0.0]);
        }
    }

    #[test]
    fn its_clicks_are_the_recordings() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../promo/promo.config.json")).unwrap();
        let boot = &config["audio"]["boot"];
        let clicks: Vec<f64> = boot["flowClicks"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(clicks, CLICKS);
        assert_eq!(boot["bloomStartSec"].as_f64(), Some(BLOOM));
    }

    #[test]
    fn the_desktop_waits_for_the_wordmark_then_has_the_screen() {
        let lead = LEAD_IN.as_secs_f64();
        let before = Look::opening(0.0, lead + CURTAIN.as_secs_f64());
        assert_eq!(before.open, 0.0);
        assert!((before.film.unwrap().word - 0.92).abs() < 1e-9, "the wordmark is whole");
        let end = Look::opening(0.0, opening_secs());
        assert_eq!(end.open, 1.0);
        let film = end.film.unwrap();
        assert!(film.slots.iter().all(|s| s.alpha == 0.0) && film.word == 0.0 && film.pad.alpha == 0.0);
        let back = Look::returning(0.3, returning_secs());
        assert_eq!(back.open, 1.0);
        assert_eq!(Look::closing(0.0, screen()).open, 1.0, "from the whole desktop");
    }

    #[test]
    fn a_shutdown_has_no_jumps() {
        let mut last = Look::closing(0.0, screen());
        for i in 1..(closing_secs() * 240.0) as usize {
            let look = Look::closing(i as f64 / 240.0, screen());
            assert!(look.open <= last.open && last.open - look.open < 0.03);
            let (a, b) = (look.film.unwrap(), last.film.unwrap());
            for (a, b) in a.slots.iter().zip(&b.slots) {
                assert!((a.x - b.x).abs() < 2.0 && (a.y - b.y).abs() < 1.5, "{a:?} {b:?}");
                assert!((a.sx - b.sx).abs() < 0.02 && (a.alpha - b.alpha).abs() < 0.03);
            }
            last = look;
        }
        // The film's row has reached the splash's, so one can stand in for the other.
        let film = last.film.unwrap();
        for (slot, piece) in film.slots.iter().zip(&last.pieces) {
            let k = film_unit(screen());
            assert!((slot.x * k - piece.x).abs() < 0.2 && slot.y.abs() * k < 0.2);
            assert!((slot.sx * k * SHAPE / 64.0 * 44.0 - SIZE).abs() < 0.2);
        }
    }

    #[test]
    fn the_wordmark_is_centred() {
        let Some(font) = word_font() else { return };
        for screen in [(1280, 800), (3840, 2160)] {
            let (w, h, px) = draw_word(font, screen.into(), 0);
            let lit = |x: i32| (0..h).any(|y| px[((y * w + x) * 4 + 3) as usize] > 60);
            let left = (0..w).find(|x| lit(*x)).unwrap();
            let right = w - 1 - (0..w).rev().find(|x| lit(*x)).unwrap();
            assert!((left - right).abs() <= 2, "{left} {right}");
        }
    }

    #[test]
    fn dump_reveal_shaders() {
        if let Some(dir) = std::env::var_os("EVO_SHADER_DUMP") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("reveal-row.frag"), row_shader()).unwrap();
            std::fs::write(dir.join("reveal-film.frag"), film_shader()).unwrap();
            // And what they are told, for a look at the film without a machine.
            let screen: Size<i32, Physical> = (1920, 1080).into();
            let mut out = String::new();
            for i in 0..=175 {
                let t = i as f64 / 60.0;
                let look = Look::playing(t);
                let told = uniforms(&Draws::Film(Box::new(look.film.unwrap()), look.open), Rectangle::from_size(screen), screen, screen.h / 2, 1.0);
                let told: Vec<_> = told.iter().map(|u| format!("{}={:?}", u.name, u.value)).collect();
                out += &format!("{t:.4};{}\n", told.join(";"));
            }
            std::fs::write(dir.join("reveal-film.txt"), out).unwrap();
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
