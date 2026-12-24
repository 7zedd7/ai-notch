//! Agent icons, drawn with cairo: Claude's robot (`claude.rs`), ChatGPT's bot, or its pet when the ChatGPT app has one
//! downloaded (`pet.rs`), Grok Build's (Cursor's) cube and Antigravity's rainbow arch.
//! `draw` gives them all the same light and the same reactions; how each of them works is its own.
//!
//! Units: an icon is 1 high, x = 0 is its middle, y points down and it stands on y = 0.98.
use std::f64::consts::{PI, TAU};
use std::time::Instant;

use cairo::{Context, Extend, LineCap, LineJoin, LinearGradient, RadialGradient};

use crate::indicator::{AMBER, GREEN, RED, Rgb, agent_color};
use crate::state::{Agent, DONE_FLASH};
use crate::{claude, pet};

/// Which scene a mascot plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    /// idle: one still frame (the notch never ticks while idle)
    Sleep,
    /// thinking / running a tool
    Work,
    /// waiting for the user's approval
    Alert,
    /// just finished / just failed: how far through its flash it is (0..1); 1 is the still frame that stays
    Done(f64),
    Error(f64),
}

impl Scene {
    pub fn done(since: Instant) -> Scene {
        Scene::Done(flash(since))
    }

    pub fn error(since: Instant) -> Scene {
        Scene::Error(flash(since))
    }
}

fn flash(since: Instant) -> f64 {
    (since.elapsed().as_secs_f64() / DONE_FLASH.as_secs_f64()).min(1.0)
}

/// Icons drawn from a wide image (Claude's robot, sprite-sheet pets) get a wider slot.
pub fn wide(agent: Agent) -> bool {
    agent == Agent::Claude || pet::get(agent).is_some()
}

/// Room (px) every icon gets around its w×h box, so hops, bubbles and glows are not cut off.
pub const BLEED: i32 = 3;

/// Draws `agent`'s icon playing `scene` at time `t` (seconds) into a w×h area.
pub fn draw(cr: &Context, w: f64, h: f64, agent: Agent, scene: Scene, t: f64) {
    // the light it stands in, how far that reaches, and the height smoke leaves it at
    let (own, reach, vent) = match agent {
        Agent::Claude => (agent_color(agent), 0.64, 0.30),
        Agent::Codex => (BLUE, 0.44, 0.14), // its brand green would look like "done" here
        Agent::Cursor => (agent_color(agent), 0.46, 0.40),
        Agent::Antigravity => ((0.45, 0.62, 1.0), 0.50, 0.45),
        Agent::Custom => (agent_color(agent), 0.40, 0.20),
    };
    let roomy = w > h * 1.2; // is there space beside the icon?
    cr.save().ok();
    cr.scale(h, h);
    cr.translate(w / h / 2.0, 0.0);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    match scene {
        Scene::Sleep => {}
        Scene::Work => floor(cr, reach, own, 0.6),
        Scene::Alert => {
            glow(cr, (0.0, 0.55), reach * 1.05, AMBER, 0.34 + 0.14 * (t * TAU * 2.0 / BEAT).sin());
            floor(cr, reach, AMBER, 0.9);
        }
        Scene::Done(p) => floor(cr, reach, GREEN, 0.9 * (1.0 - p)),
        Scene::Error(p) => floor(cr, reach, RED, 0.85 - 0.4 * p),
    }
    // asleep it is dimmed; when it fails its colours burn out
    let tint = match scene {
        Scene::Sleep => Some((INK, 0.42)),
        Scene::Error(p) => Some((mix(RED, INK, 0.42), 0.43 * (p * 5.0).min(1.0))),
        _ => None,
    };
    if tint.is_some() {
        cr.push_group();
    }
    cr.save().ok();
    if scene == Scene::Alert && !roomy {
        cr.translate(-0.06, 0.0); // makes way for the bubble
    }
    match (pet::get(agent), agent) {
        (Some(pet), _) => {
            // its frames are fitted in px, and none of them hops
            cr.translate(-w / h / 2.0, -lift(scene, t));
            cr.scale(1.0 / h, 1.0 / h);
            pet.draw(cr, w, h, scene, t);
        }
        (_, Agent::Claude) => claude::draw(cr, scene, t),
        (_, Agent::Codex) => bot(cr, scene, t),
        (_, Agent::Cursor) => cube(cr, scene, t),
        (_, Agent::Antigravity) => arch(cr, scene, t),
        (_, Agent::Custom) => circle(cr, own, scene, t),
    }
    cr.restore().ok();
    if let Some((c, a)) = tint
        && let Ok(icon) = cr.pop_group()
    {
        let _ = cr.set_source(&icon);
        let _ = cr.paint();
        set(cr, c, a);
        let _ = cr.mask(&icon); // tints only the icon's own pixels
    }
    match scene {
        Scene::Alert => bubble(cr, if roomy { 14.5 / 30.0 } else { 8.0 / 30.0 }, t),
        Scene::Done(p) if p < 1.0 => confetti(cr, p, own, if roomy { 0.44 } else { 0.26 }),
        Scene::Error(p) => smoke(cr, vent, p),
        Scene::Sleep => zz(cr, if roomy { 0.46 } else { 0.30 }),
        _ => {}
    }
    cr.restore().ok();
}

// ━━━━━━ Motion ━━━━━━

/// The beat (s) every loop fits into once or twice, so a busy notch moves together.
pub const BEAT: f64 = 1.4;

/// How far `t` has come from `a` to `b` (0..1).
pub fn seg(t: f64, a: f64, b: f64) -> f64 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

pub fn smooth(p: f64) -> f64 {
    p * p * (3.0 - 2.0 * p)
}

fn ease_out(p: f64) -> f64 {
    1.0 - (1.0 - p).powi(3)
}

/// 0 to 1, wobbling as it arrives.
fn spring(p: f64) -> f64 {
    1.0 - (-6.0 * p).exp() * (p * 11.0).cos()
}

/// Height of something thrown up at 0 that lands at 1.
pub fn hop(p: f64) -> f64 {
    if (0.0..1.0).contains(&p) { 4.0 * p * (1.0 - p) } else { 0.0 }
}

/// How an icon asks for you: two hops and a rest, over and over.
pub fn call_hop(t: f64) -> f64 {
    let p = (t % BEAT) / 0.28;
    hop(p) + hop(p - 1.0)
}

/// How high icons that can't hop by themselves (pets, the plain ring) are thrown.
fn lift(scene: Scene, t: f64) -> f64 {
    match scene {
        Scene::Alert => 0.09 * call_hop(t),
        Scene::Done(p) => 0.10 * hop(p / 0.6),
        _ => 0.0,
    }
}

// ━━━━━━ Paint ━━━━━━

type Point = (f64, f64);

pub const WHITE: Rgb = (1.0, 1.0, 1.0);
pub const BLACK: Rgb = (0.0, 0.0, 0.0);
const INK: Rgb = (0.10, 0.08, 0.12);
const GOLD: Rgb = (1.0, 0.84, 0.36);

pub fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb {
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

pub fn set(cr: &Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

/// Paints the next shape with colours (position, colour, opacity) fading from one point to another.
pub fn fade(cr: &Context, from: Point, to: Point, stops: &[(f64, Rgb, f64)]) {
    let g = LinearGradient::new(from.0, from.1, to.0, to.1);
    for (at, c, a) in stops {
        g.add_color_stop_rgba(*at, c.0, c.1, c.2, *a);
    }
    let _ = cr.set_source(&g);
}

pub fn rrect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn poly(cr: &Context, pts: &[Point]) {
    cr.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        cr.line_to(p.0, p.1);
    }
    cr.close_path();
}

pub fn dot(cr: &Context, (x, y): Point, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

fn line(cr: &Context, pts: &[Point], width: f64) {
    cr.set_line_width(width);
    cr.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        cr.line_to(p.0, p.1);
    }
    let _ = cr.stroke();
}

/// Fills the path like something round and lit from the top left: lighter above, darker below, with a rim.
pub fn solid(cr: &Context, (top, bottom): (f64, f64), c: Rgb, rim: f64) {
    fade(cr, (0.0, top), (0.0, bottom), &[(0.0, mix(c, WHITE, 0.24), 1.0), (0.45, c, 1.0), (1.0, mix(c, BLACK, 0.30), 1.0)]);
    let _ = cr.fill_preserve();
    let (left, _, right, _) = cr.path_extents().unwrap_or_default();
    let (lit, shade) = (mix(c, WHITE, 0.62), mix(c, BLACK, 0.45));
    fade(cr, (left, top), (left + (right - left) * 0.45, bottom), &[(0.0, lit, 0.95), (0.5, c, 0.25), (1.0, shade, 0.95)]);
    cr.set_line_width(rim);
    let _ = cr.stroke();
}

/// A soft round glow of colour `c` around (x, y).
pub fn glow(cr: &Context, (x, y): Point, r: f64, c: Rgb, alpha: f64) {
    let g = RadialGradient::new(x, y, 0.0, x, y, r);
    g.add_color_stop_rgba(0.0, c.0, c.1, c.2, alpha);
    g.add_color_stop_rgba(1.0, c.0, c.1, c.2, 0.0);
    let _ = cr.set_source(&g);
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

// ━━━━━━ What every icon shares ━━━━━━

/// The pool of light an icon stands in.
fn floor(cr: &Context, reach: f64, c: Rgb, alpha: f64) {
    cr.save().ok();
    cr.translate(0.0, 0.98);
    cr.scale(1.0, 0.24);
    glow(cr, (0.0, 0.0), reach, c, alpha);
    cr.restore().ok();
}

/// One eye of height `s`; its shape tells the state. `glint`: the colour of the light in it.
pub fn eye(cr: &Context, (x, y): Point, s: f64, scene: Scene, t: f64, ink: Rgb, glint: Option<Rgb>) {
    set(cr, ink, 1.0);
    let open = |w: f64, h: f64| {
        rrect(cr, x - s * w / 2.0, y - s * h / 2.0, s * w, s * h, s * w.min(h) * 0.42);
        let _ = cr.fill();
        if let Some(c) = glint
            && h > 0.6
        {
            set(cr, c, 0.95);
            dot(cr, (x - s * w * 0.17, y - s * h * 0.22), s * 0.13);
        }
    };
    let lid = |width: f64, dy: f64, from: f64, to: f64| {
        cr.set_line_width(s * width);
        cr.new_sub_path();
        cr.arc(x, y + s * dy, s * 0.39, from * PI, to * PI);
        let _ = cr.stroke();
    };
    match scene {
        Scene::Work => open(0.68, (1.0 - hop(t % (BEAT * 2.0) / 0.16)).max(0.2)), // blinks now and then
        Scene::Alert => open(0.78, 1.18),
        Scene::Done(_) => lid(0.27, 0.22, 1.12, 1.88),
        Scene::Sleep => lid(0.22, -0.12, 0.14, 0.86),
        Scene::Error(_) => {
            let d = s * 0.33;
            line(cr, &[(x - d, y - d), (x + d, y + d)], s * 0.24);
            line(cr, &[(x - d, y + d), (x + d, y - d)], s * 0.24);
        }
    }
}

/// "I need you": an amber speech bubble that pops with every pair of hops. `x`: the tip of its tail.
fn bubble(cr: &Context, x: f64, t: f64) {
    let p = (t / BEAT).fract();
    let size = 1.0 - 0.20 * (-p * 6.0).exp() * (p * 5.0 * PI).sin().abs(); // it bounces, but never past the edge
    cr.save().ok();
    cr.translate(x, 0.3);
    // from here on in px of a 30 px icon, in whole ones, so that the "!" is sharp once the bubble rests
    cr.scale(size / 30.0, size / 30.0);
    set(cr, AMBER, 1.0);
    poly(cr, &[(-1.0, -4.0), (-1.5, 2.5), (4.5, -1.0)]);
    let _ = cr.fill(); // on its own: where outlines overlap they could cut a hole
    rrect(cr, -2.0, -11.0, 11.0, 11.0, 3.5);
    let _ = cr.fill();
    set(cr, INK, 1.0);
    cr.rectangle(2.0, -10.0, 3.0, 6.0);
    cr.rectangle(2.0, -3.0, 3.0, 2.0);
    let _ = cr.fill();
    cr.restore().ok();
}

/// It is done: a popper at each side, `beside` its middle, so nothing flies across its face.
fn confetti(cr: &Context, p: f64, own: Rgb, beside: f64) {
    let colors = [GREEN, GOLD, mix(own, WHITE, 0.25), GREEN, GOLD, WHITE];
    for i in 0..14 {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let (far, high) = ((i * 5 % 7) as f64 / 6.0, (i * 3 % 7) as f64 / 6.0);
        cr.save().ok();
        cr.translate(
            side * (beside + (0.05 + 0.22 * far) * ease_out(p)),
            0.52 - (0.22 + 0.42 * high) * ease_out(p) + 0.52 * p * p,
        );
        cr.rotate(i as f64 + p * 9.0);
        cr.scale(1.0, 0.35 + 0.65 * (p * 14.0 + i as f64).cos().abs()); // fluttering
        set(cr, colors[(i / 2 + i % 2 * 3) % 6], 1.0 - p.powi(4));
        cr.rectangle(-0.045, -0.035, 0.09, 0.07);
        let _ = cr.fill();
        cr.restore().ok();
    }
}

/// Smoke from something that just broke, rising from height `y`.
fn smoke(cr: &Context, y: f64, p: f64) {
    for i in 0..3 {
        let q = seg(p, 0.15 + i as f64 * 0.12, 0.75 + i as f64 * 0.12);
        if q > 0.0 && q < 1.0 {
            set(cr, (0.6, 0.55, 0.6), 0.5 * (1.0 - q));
            dot(cr, ((i as f64 - 1.0) * 0.09 + 0.04 * (q * 6.0).sin(), y - q * 0.34), 0.05 + 0.06 * q);
        }
    }
}

fn zz(cr: &Context, x: f64) {
    set(cr, (0.62, 0.65, 0.75), 0.85);
    for (x, y, s) in [(x, 0.18, 0.05), (x + 0.13, 0.06, 0.065)] {
        line(cr, &[(x - s, y - s), (x + s, y - s), (x - s, y + s), (x + s, y + s)], s * 0.7);
    }
}

// ━━━━━━ Grok Build (a Cursor build on Linux): the logo's cube, which twists open ━━━━━━

/// The part of the cube between heights y0 and y1 (-1..1), turned by `a` around its upright axis.
/// All of it at 0 is the logo, inverted for the dark notch: a light cube with a dark arrow facet.
fn layer(cr: &Context, a: f64, y0: f64, y1: f64) {
    let (sin, cos) = a.sin_cos();
    // a point of the cube on screen; x, z: across the floor (z towards you), y: up; corners at distance 1
    let at = |x: f64, y: f64, z: f64| (0.419 * (x * cos - z * sin), 0.2295 * (x * sin + z * cos - y));
    let corners = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    let mut faces = vec![(corners.map(|(x, z)| at(x, y1, z)), 1.0)]; // the top
    for k in 0..4 {
        let ((x0, z0), (x1, z1)) = (corners[k], corners[(k + 1) % 4]);
        let (near, right) = (a + (k as f64 + 0.5) * PI / 2.0).sin_cos(); // which way this side faces
        if near > 0.0 {
            faces.push(([at(x0, y1, z0), at(x1, y1, z1), at(x1, y0, z1), at(x0, y0, z0)], 0.79 + 0.14 * near - 0.13 * right));
        }
    }
    cr.set_line_width(0.075); // rounds the outline's corners
    for outline in [true, false] {
        for (pts, lit) in &faces {
            poly(cr, pts);
            let c = mix(BLACK, (0.95, 0.965, 1.0), *lit);
            // shaded over the whole height of the cube, so its parts match when it is closed
            let top = pts[0].1.min(pts[1].1) - 0.2295 * (1.0 - y1);
            let bottom = pts[2].1.max(pts[3].1) + 0.2295 * (y0 + 1.0);
            if *lit == 1.0 {
                set(cr, mix(c, WHITE, 0.5), 1.0);
            } else {
                fade(cr, (0.0, top), (0.0, bottom), &[(0.0, mix(c, WHITE, 0.22), 1.0), (1.0, mix(c, BLACK, 0.14), 1.0)]);
            }
            let _ = if outline { cr.stroke() } else { cr.fill() };
        }
    }
    // the arrow facet: folded over the front edge, half on the top and half on the side right of it
    if y1 == 1.0 {
        poly(cr, &[(-0.82, 0.03), (0.82, 0.01), (0.74, 0.26), (0.02, 0.98), (-0.05, 0.85)].map(|(x, z)| at(x, 1.0, z)));
    }
    if (a + PI / 4.0).sin() > 0.0 {
        // its right edge runs from (0.74, top) down to the front edge, near the bottom
        let edge = |y: f64| (0.74 * (y + 0.68) / 1.68).max(0.03);
        let low = y0.max(-0.68);
        poly(cr, &[at(edge(y1), y1, 1.0 - edge(y1)), at(0.0, y1, 1.0), at(0.0, low, 1.0), at(edge(low), low, 1.0 - edge(low))]);
    }
    let glass = [(0.0, (0.17, 0.19, 0.29), 1.0), (0.45, (0.07, 0.075, 0.11), 1.0), (1.0, (0.03, 0.035, 0.05), 1.0)];
    fade(cr, (-0.2, -0.3), (0.2, 0.4), &glass);
    let _ = cr.fill();
}

fn cube(cr: &Context, scene: Scene, t: f64) {
    let p = (t / BEAT).fract();
    // how far the top half is raised and turned, how far the bottom half is turned; `slip`: the top slides off
    let (mut up, mut pop, mut head, mut body, mut squash, mut tilt, mut slip) = (0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let mut lamp = (0.55, 0.62, 1.0); // the light inside
    match scene {
        Scene::Work => {
            // the top half pops up, spins once around and slams shut; the bottom half recoils
            pop = 0.115 * (ease_out(seg(p, 0.08, 0.26)) - smooth(seg(p, 0.62, 0.72)).powi(2));
            head = TAU * smooth(seg(p, 0.10, 0.68)) % TAU;
            body = -0.9 * (smooth(seg(p, 0.12, 0.38)) - smooth(seg(p, 0.42, 0.68)));
            squash = 1.0 - 0.07 * hop(seg(p, 0.0, 0.12)) - 0.12 * hop(seg(p, 0.71, 0.90));
        }
        Scene::Alert => {
            let j = call_hop(t);
            (up, pop, squash) = (0.06 * j, 0.085 * j, 0.97 + 0.05 * j);
            tilt = 0.10 * (p * TAU).sin();
            lamp = AMBER;
        }
        Scene::Done(p) => {
            up = 0.08 * hop(p / 0.6);
            head = TAU * smooth(seg(p, 0.02, 0.6));
            body = head;
            squash = 1.0 - 0.11 * hop(seg(p, 0.6, 0.85));
        }
        Scene::Error(p) => {
            let q = spring(seg(p, 0.05, 0.9));
            (slip, tilt, pop) = (0.085 * q, 0.20 * q, 0.02 * q);
            lamp = RED;
        }
        Scene::Sleep => squash = 0.96,
    }
    cr.translate(0.0, 0.98 - up);
    if scene == Scene::Alert {
        cr.rotate(tilt);
    }
    cr.scale(0.86 * (2.0 - squash), 0.86 * squash);
    cr.translate(0.0, -0.4965); // its lowest corner stands on the ground
    if pop < 0.004 && head == body {
        layer(cr, head, -1.0, 1.0);
    } else {
        layer(cr, body, -1.0, 0.0);
        cr.save().ok();
        cr.translate(0.0, -pop * 0.4);
        cr.scale(1.0, 0.55);
        glow(cr, (0.0, 0.0), 0.52, lamp, (pop * 9.0).min(1.0));
        glow(cr, (0.0, 0.0), 0.30, WHITE, (pop * 7.0).min(0.9));
        cr.restore().ok();
        cr.translate(slip, -pop);
        if let Scene::Error(_) = scene {
            cr.rotate(tilt);
        }
        layer(cr, head, 0.0, 1.0);
    }
    if scene == Scene::Work && p > 0.72 {
        // closed again: a glint crosses the facet
        let x = -0.5 + seg(p, 0.72, 1.0);
        poly(cr, &[(-0.343, -0.221), (0.343, -0.227), (0.012, 0.378), (-0.021, 0.378), (-0.021, -0.035)]);
        let (clear, bright) = ((0.6, 0.8, 1.0), (0.7, 0.86, 1.0));
        fade(cr, (x - 0.16, 0.0), (x + 0.16, 0.08), &[(0.0, clear, 0.0), (0.5, bright, 0.95), (1.0, clear, 0.0)]);
        let _ = cr.fill();
    }
}

// ━━━━━━ Antigravity: the rainbow arch, swimming through the air while its colours stream ━━━━━━

const RAINBOW: [Rgb; 6] =
    [(0.42, 0.80, 0.34), (0.96, 0.80, 0.24), (1.0, 0.46, 0.22), (0.96, 0.27, 0.30), (0.62, 0.42, 0.95), (0.26, 0.60, 1.0)];

/// The mark standing on y = 0, `tall` times its height; `grip` pulls its feet together, `drag` leaves them behind.
fn arch_path(cr: &Context, tall: f64, grip: f64, drag: f64) {
    let at = |x: f64, y: f64| {
        let foot = (y / 475.0).powi(2); // 0 at the top, 1 at the feet
        (((x - 250.0) * (1.0 - grip * foot) + drag * 500.0 * foot) / 500.0, (y - 475.0) / 500.0 * tall)
    };
    let c = |a: [f64; 6]| {
        let (p, q, r) = (at(a[0], a[1]), at(a[2], a[3]), at(a[4], a[5]));
        cr.curve_to(p.0, p.1, q.0, q.1, r.0, r.1);
    };
    let start = at(8.0, 440.0);
    cr.move_to(start.0, start.1);
    c([95.0, 370.0, 140.0, 18.0, 250.0, 18.0]);
    c([360.0, 18.0, 405.0, 370.0, 492.0, 440.0]);
    c([505.0, 452.0, 488.0, 480.0, 455.0, 470.0]);
    c([395.0, 450.0, 335.0, 268.0, 250.0, 268.0]);
    c([165.0, 268.0, 105.0, 450.0, 45.0, 470.0]);
    c([12.0, 480.0, -5.0, 452.0, 8.0, 440.0]);
    cr.close_path();
}

fn arch(cr: &Context, scene: Scene, t: f64) {
    let (mut up, mut grip, mut drag, mut tilt, mut face) = (0.0, 0.0, 0.0, 0.0, 1.0f64);
    let tall;
    let p = (t / BEAT).fract();
    // how far its colours have streamed, and how far down they reach (0: the mark's own blue feet)
    let (mut flow, mut wash) = (0.0, 0.0);
    match scene {
        Scene::Work => {
            // like a jellyfish: its feet snap together and push it up, then it glides down while they open again
            let squeeze = smooth(seg(p, 0.0, 0.22)) - smooth(seg(p, 0.34, 0.96));
            up = 0.02 + 0.10 * (smooth(seg(p, 0.06, 0.40)) - smooth(seg(p, 0.45, 1.0)));
            (tall, grip) = (0.90 + 0.10 * squeeze, 0.56 * squeeze);
            let sway = t * TAU / (BEAT * 2.0);
            (tilt, drag) = (0.12 * sway.sin(), -0.10 * sway.cos());
            (flow, wash) = (p, 1.0);
            // what it pushes away
            for (i, late) in [0.10, 0.0, 0.14, 0.04, 0.08].into_iter().enumerate() {
                let q = seg(p, 0.08 + late, 0.55 + late * 1.5);
                if q > 0.0 && q < 1.0 {
                    set(cr, mix(RAINBOW[(i * 2 + 1) % 6], WHITE, 0.2), 1.0 - q);
                    dot(cr, ((i as f64 - 2.0) * (0.04 + 0.07 * q), 0.66 + 0.38 * ease_out(q)), 0.045);
                }
            }
        }
        Scene::Alert => {
            let j = call_hop(t);
            (up, tall, grip) = (0.075 * j, 0.94 + 0.05 * j, 0.05 + 0.22 * j);
            tilt = 0.09 * (p * TAU).sin();
        }
        Scene::Done(p) => {
            // jumps and twirls once
            let j = hop(p / 0.62);
            (up, grip) = (0.09 * j, 0.24 * j);
            tall = 1.0 - 0.07 * hop(seg(p, 0.62, 0.8));
            face = (TAU * smooth(seg(p, 0.02, 0.62))).cos();
            (flow, wash) = (ease_out(p), 1.0 - smooth(seg(p, 0.6, 1.0)));
        }
        Scene::Error(p) => tall = 1.0 - 0.46 * spring(seg(p, 0.0, 0.8)), // the air goes out of it
        Scene::Sleep => tall = 0.92,
    }
    cr.translate(0.0, 0.47 - up);
    cr.rotate(tilt);
    cr.translate(0.0, 0.5);
    cr.scale(face.signum() * face.abs().max(0.36), 1.0);
    arch_path(cr, tall, grip, drag);
    let Ok(path) = cr.copy_path() else { return };
    let blues = [(0.0, (0.24, 0.56, 1.0), 1.0), (0.62, (0.20, 0.50, 0.98), 1.0), (1.0, (0.42, 0.68, 1.0), 1.0)];
    fade(cr, (0.0, -0.62 * tall), (0.0, 0.0), &blues);
    let _ = cr.fill_preserve();
    cr.clip();
    // the rainbow over it, repeating every 1.3, fades out downwards
    let shift = flow * 1.3 - 0.25;
    let hue = LinearGradient::new(shift, 0.0, shift + 1.3, 0.0);
    hue.set_extend(Extend::Repeat);
    for (at, c) in [0.0, 0.10, 0.19, 0.31, 0.54, 0.77, 1.0].into_iter().zip(RAINBOW.iter().chain(RAINBOW.first())) {
        hue.add_color_stop_rgb(at, c.0, c.1, c.2);
    }
    let _ = cr.set_source(&hue);
    let veil = LinearGradient::new(0.0, -0.92 * tall, 0.0, 0.0);
    for (at, a) in [(0.0, 1.0), (0.30, 1.0), (0.62 + 0.3 * wash, 0.75 * wash), (1.0, 0.45 * wash)] {
        veil.add_color_stop_rgba(at, 0.0, 0.0, 0.0, a);
    }
    let _ = cr.mask(&veil);
    // it is round: shade along its lower right and inner edges, a shine along the upper left ones
    for (d, c, a, low, width) in [(-1.0, (0.05, 0.05, 0.25), 0.30, 0.21, 0.08), (1.0, WHITE, 0.55, 0.055, 0.055)] {
        cr.save().ok();
        cr.translate(0.014 * d, 0.020 * d);
        cr.append_path(&path);
        cr.restore().ok();
        cr.set_line_width(width);
        fade(cr, (0.0, -0.92 * tall), (0.0, -0.10 * tall), &[(0.0, c, a), (1.0, c, low)]);
        let _ = cr.stroke();
    }
    glow(cr, (-0.075, -0.78 * tall), 0.12, WHITE, 0.42);
}

// ━━━━━━ ChatGPT without a pet: a little bot with a cloud for a head and a terminal for a face ━━━━━━

const BLUE: Rgb = (0.33, 0.47, 0.98);

/// The puffs its head is made of, clockwise: x, y (from the head's middle), radius.
const CLOUD: [(f64, f64, f64); 7] = [
    (-0.075, -0.142, 0.155),
    (0.140, -0.122, 0.135),
    (0.246, 0.030, 0.124),
    (0.176, 0.152, 0.128),
    (0.0, 0.150, 0.136),
    (-0.176, 0.152, 0.128),
    (-0.246, 0.012, 0.126),
];

/// One outline around overlapping circles, given clockwise.
fn cloud(cr: &Context, puffs: &[(f64, f64, f64)]) {
    // where one circle meets the next, on the outside
    let meet = |(x0, y0, r0): (f64, f64, f64), (x1, y1, r1): (f64, f64, f64)| {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let d = dx.hypot(dy);
        let along = (d * d + r0 * r0 - r1 * r1) / (2.0 * d);
        let aside = (r0 * r0 - along * along).max(0.0).sqrt();
        (x0 + (along * dx + aside * dy) / d, y0 + (along * dy - aside * dx) / d)
    };
    let n = puffs.len();
    cr.new_sub_path();
    for (i, &(x, y, r)) in puffs.iter().enumerate() {
        let (from, to) = (meet(puffs[(i + n - 1) % n], puffs[i]), meet(puffs[i], puffs[(i + 1) % n]));
        cr.arc(x, y, r, (from.1 - y).atan2(from.0 - x), (to.1 - y).atan2(to.0 - x));
    }
    cr.close_path();
}

fn bot(cr: &Context, scene: Scene, t: f64) {
    let ink = match scene {
        Scene::Alert => AMBER,
        Scene::Done(_) => (0.45, 1.0, 0.68),
        Scene::Error(_) => (1.0, 0.45, 0.42),
        _ => (0.45, 0.97, 0.93),
    };
    // `turn`: which way it faces; `nod`: its head moves down
    let (mut x, mut up, mut squash, mut tilt, mut turn, mut nod) = (0.0, 0.0, 1.0, 0.0, 0.22, 0.0);
    // where its hands are, and its feet (y: how far they are off the ground)
    let (mut hands, mut feet) = ([(-0.225, 0.86), (0.225, 0.86)], [(-0.08, 0.0), (0.08, 0.0)]);
    let mut sits = false;
    match scene {
        Scene::Work => {
            // runs one way, turns around and runs back
            let p = (t / (BEAT * 2.0)).fract();
            let side = 1.0 - 2.0 * (smooth(seg(p, 0.42, 0.5)) - smooth(seg(p, 0.92, 1.0)));
            x = -0.05 + 0.10 * (seg(p, 0.0, 0.46) - seg(p, 0.5, 0.96));
            let stride = p * TAU * 7.0;
            let air = stride.sin().abs();
            (up, squash) = (0.02 + 0.055 * air, 1.0 - 0.07 * (1.0 - air).powi(3));
            (turn, tilt) = (0.68 * side, 0.13 * side);
            nod = 0.02 * (stride * 2.0 - 0.8).sin();
            for (i, (hand, foot)) in hands.iter_mut().zip(&mut feet).enumerate() {
                let (sin, cos) = (stride + i as f64 * PI).sin_cos();
                *foot = ([-0.03, 0.03][i] + side * 0.17 * cos, 0.09 * sin.max(0.0));
                *hand = ([-0.19, 0.19][i] - side * 0.11 * cos, 0.85 - 0.05 * cos.abs());
            }
            // dust behind it
            for i in 0..3 {
                let q = (p * 7.0 + i as f64 / 3.0).fract();
                set(cr, (0.75, 0.82, 1.0), 0.75 * (1.0 - q));
                dot(cr, (x - side * (0.16 + 0.34 * q), 0.95 - (0.10 + 0.03 * i as f64) * q), 0.028 + 0.03 * q);
            }
        }
        Scene::Alert => {
            let j = call_hop(t);
            (up, squash, turn) = (0.09 * j, 0.97 + 0.05 * j, 0.0);
            let wave = (t * TAU * 3.0 / BEAT).sin();
            hands = [(-0.41 - 0.02 * wave, 0.55 - 0.09 * wave), (0.235, 0.84)];
        }
        Scene::Done(p) => {
            // jumps with its arms up and spins once
            let (j, cheer) = (hop(p / 0.6), 1.0 - smooth(seg(p, 0.65, 1.0)));
            up = 0.085 * j + 0.03 * hop((p - 0.6) / 0.25);
            squash = 1.0 + 0.03 * j - 0.08 * hop(seg(p, 0.6, 0.8));
            turn += TAU * smooth(seg(p, 0.04, 0.6));
            hands = [-1.0, 1.0].map(|side| (side * (0.225 + 0.14 * cheer), 0.86 - 0.26 * cheer));
        }
        Scene::Error(p) => {
            // its legs give way: it sits down hard
            let q = smooth(seg(p, 0.1, 0.35));
            up = -0.085 * q + 0.03 * hop((p - 0.35) / 0.18);
            (tilt, turn, sits) = (0.12 * spring(seg(p, 0.2, 1.0)), 0.0, p > 0.2);
            hands = [(-0.255, 0.85), (0.255, 0.85)];
            feet = [(-0.08 - 0.05 * q, -up), (0.08 + 0.05 * q, -up)]; // they stay on the ground
        }
        Scene::Sleep => {
            (turn, nod) = (0.12, 0.025);
            hands = [(-0.21, 0.88), (0.21, 0.88)];
        }
    }
    let (sin, cos) = turn.sin_cos();
    cr.translate(x, 0.98 - up);
    cr.rotate(tilt);
    cr.scale(2.0 - squash, squash);
    cr.translate(0.0, -0.98);
    let limb = |from: Point, to: Point, width: f64| {
        let c = mix(BLUE, WHITE, 0.05);
        for (c, width) in [(mix(c, BLACK, 0.55), width + 0.03), (c, width - 0.01)] {
            set(cr, c, 1.0);
            line(cr, &[from, to], width);
        }
    };
    let arm = |i: usize| limb(([-0.15, 0.15][i] * cos.abs().max(0.35), 0.70), hands[i], 0.095);
    let legs = || {
        for (i, (x, off)) in feet.into_iter().enumerate() {
            // sitting, it shows you its soles
            let (hip, width) = if sits { ((x, 0.905 - off), 0.14) } else { (([-0.07, 0.07][i], 0.83), 0.115) };
            limb(hip, (x, 0.925 - off), width);
        }
    };
    let far = if sin > 0.0 { 0 } else { 1 }; // the arm behind its body
    if !sits {
        legs();
    }
    if scene == Scene::Work {
        arm(far);
    }
    rrect(cr, -0.165, 0.63, 0.33, 0.245, 0.09);
    solid(cr, (0.62, 0.89), BLUE, 0.028);
    if cos > 0.0 {
        // a small prompt on its chest
        let x = sin * 0.07;
        set(cr, WHITE, 0.95);
        line(cr, &[(x - 0.095 * cos, 0.705), (x - 0.030 * cos, 0.755), (x - 0.095 * cos, 0.805)], 0.042);
        line(cr, &[(x + 0.030 * cos, 0.758), (x + 0.095 * cos, 0.758)], 0.042);
    }
    arm(1 - far);
    if scene != Scene::Work {
        arm(far);
    }
    if sits {
        legs();
    }

    cr.translate(0.0, 0.365 + nod);
    cr.rotate(-tilt * 0.45);
    let puffs = CLOUD.map(|(x, y, r)| (x - sin * 0.035 * (y / 0.15), y, r));
    cloud(cr, &puffs);
    fade(cr, (0.0, -0.30), (0.0, 0.29), &[(0.0, (0.55, 0.70, 1.0), 1.0), (0.45, (0.35, 0.50, 1.0), 1.0), (1.0, (0.22, 0.32, 0.86), 1.0)]);
    let _ = cr.fill_preserve();
    fade(cr, (-0.30, -0.30), (0.10, 0.30), &[(0.0, (0.78, 0.88, 1.0), 0.95), (0.45, (0.40, 0.55, 1.0), 0.3), (1.0, (0.13, 0.20, 0.62), 0.95)]);
    cr.set_line_width(0.035);
    let _ = cr.stroke();
    for (x, y, r) in puffs.into_iter().take(2) {
        glow(cr, (x - r * 0.15, y - r * 0.38), r * 0.7, (0.75, 0.87, 1.0), 0.55);
    }
    if cos < 0.05 {
        return; // facing away
    }
    // the screen slides around its head as it turns
    let (x, y, w) = (sin * 0.13, 0.03, 0.54 * (0.25 + 0.75 * cos));
    rrect(cr, x - w / 2.0, y - 0.17, w, 0.34, 0.09);
    fade(cr, (0.0, y - 0.165), (0.0, y + 0.165), &[(0.0, (0.05, 0.07, 0.22), 1.0), (1.0, mix((0.09, 0.12, 0.36), ink, 0.08), 1.0)]);
    let _ = cr.fill_preserve();
    set(cr, mix(BLUE, BLACK, 0.55), 0.9);
    cr.set_line_width(0.028);
    let _ = cr.stroke();
    let face = x + sin * 0.035;
    if scene == Scene::Work {
        // its face is a prompt, and a line of text being typed after it
        set(cr, ink, 1.0);
        line(cr, &[(face - 0.18 * cos, y - 0.085), (face - 0.08 * cos, y), (face - 0.18 * cos, y + 0.085)], 0.066);
        let typed = 0.06 + 0.04 * (t * 8.0 / BEAT % 4.0).floor();
        line(cr, &[(face + 0.02, y + 0.085), (face + 0.02 + typed * cos, y + 0.085)], 0.066);
    } else {
        for side in [-1.0, 1.0] {
            eye(cr, (face + side * 0.125 * cos, y), 0.18, scene, t, ink, None);
        }
    }
    // a streak of light on the glass
    poly(cr, &[(x - w * 0.20, y - 0.15), (x - w * 0.02, y - 0.15), (x - w * 0.20, y + 0.15), (x - w * 0.36, y + 0.15)]);
    set(cr, WHITE, 0.12);
    let _ = cr.fill();
}

/// Fallback for agents without a mark: a coloured ring that pulses while working.
fn circle(cr: &Context, c: Rgb, scene: Scene, t: f64) {
    let pulse = if scene == Scene::Work { (t * TAU * 2.0 / BEAT).sin() * 0.06 } else { 0.0 };
    set(cr, c, 1.0);
    cr.set_line_width(0.12);
    cr.arc(0.0, 0.54 - lift(scene, t), 0.32 + pulse, 0.0, TAU);
    let _ = cr.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mascot_draws_every_scene() {
        let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, 24, 24).unwrap();
        let cr = Context::new(&surf).unwrap();
        for a in [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Antigravity, Agent::Custom] {
            for s in [Scene::Sleep, Scene::Work, Scene::Alert, Scene::Done(0.3), Scene::Error(0.7)] {
                for t in [0.0, 0.1, 0.7, 1.31, 9.9] {
                    draw(&cr, 24.0, 24.0, a, s, t);
                }
            }
        }
    }

    #[test]
    fn hops_go_up_and_come_back() {
        assert!(call_hop(0.14) > 0.9 && call_hop(0.42) > 0.9); // both hops
        assert_eq!(call_hop(0.9), 0.0); // resting part of the cycle
        for (scene, t) in [(Scene::Alert, 0.14), (Scene::Done(0.3), 0.0)] {
            assert!(lift(scene, t) > 0.08, "{scene:?} stays on the ground");
        }
        for scene in [Scene::Done(1.0), Scene::Error(1.0), Scene::Sleep, Scene::Work] {
            assert_eq!(lift(scene, 0.14), 0.0, "{scene:?} leaves the ground");
        }
    }

    const AGENTS: [Agent; 4] = [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Antigravity];

    /// One frame as the strip draws it: the icon 30 px tall with BLEED around it. (width, BGRA pixels)
    fn frame(agent: Agent, scene: Scene, t: f64) -> (usize, Vec<[u8; 4]>) {
        let w = if wide(agent) { 45 } else { 30 };
        let mut surf = cairo::ImageSurface::create(cairo::Format::ARgb32, w + 2 * BLEED, 30 + 2 * BLEED).unwrap();
        let cr = Context::new(&surf).unwrap();
        cr.translate(BLEED as f64, BLEED as f64);
        draw(&cr, w as f64, 30.0, agent, scene, t);
        drop(cr);
        let px = surf.data().unwrap().as_chunks::<4>().0.to_vec();
        ((w + 2 * BLEED) as usize, px)
    }

    /// A working icon has to be seen working at 30 px: a good part of it changes ten times a second.
    #[test]
    fn working_icons_visibly_move() {
        for a in AGENTS {
            let frames: Vec<_> = (0..24).map(|i| frame(a, Scene::Work, i as f64 * 0.1).1).collect();
            let changed = |f: &[Vec<[u8; 4]>]| f[0].iter().zip(&f[1]).filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 40)).count();
            let drawn = frames[0].iter().filter(|p| p[3] > 128).count();
            let share = frames.windows(2).map(changed).sum::<usize>() as f64 / 23.0 / drawn as f64;
            eprintln!("{a:?}: {:.0}% changes per 0.1 s", share * 100.0);
            assert!(share > 0.3, "{a:?} looks static: only {:.0}% of it changes per 0.1 s", share * 100.0);
        }
    }

    /// No hop, lean or spin may push an icon out of its area, where it would be cut off flat.
    #[test]
    fn icons_are_never_cut_off() {
        for a in AGENTS {
            for i in 0..60 {
                let t = i as f64 * 0.05;
                for s in [Scene::Sleep, Scene::Work, Scene::Alert, Scene::Done(t.min(1.0)), Scene::Error(t.min(1.0))] {
                    let (w, px) = frame(a, s, t);
                    let solid = px.iter().enumerate().filter(|(i, p)| {
                        let (x, y) = (i % w, i / w);
                        (x == 0 || y == 0 || x == w - 1 || y == px.len() / w - 1) && p[3] > 160
                    });
                    assert_eq!(solid.count(), 0, "{a:?} {s:?} at {t:.2} s touches the edge");
                }
            }
        }
    }

    /// Loops have to join up: between two frames an icon may land hard, but it never leaps.
    #[test]
    fn motion_never_jumps() {
        let middle = |(w, px): (usize, Vec<[u8; 4]>)| {
            let (mut x, mut y, mut sum) = (0.0, 0.0, 0.0);
            for (i, p) in px.iter().enumerate() {
                let a = p[3] as f64;
                (x, y, sum) = (x + a * (i % w) as f64, y + a * (i / w) as f64, sum + a);
            }
            (x / sum, y / sum)
        };
        for a in AGENTS {
            for s in [Scene::Work, Scene::Alert] {
                let path: Vec<_> = (0..200).map(|i| middle(frame(a, s, i as f64 / 30.0))).collect();
                for (i, p) in path.windows(2).enumerate() {
                    let (dx, dy) = (p[1].0 - p[0].0, p[1].1 - p[0].1);
                    assert!(dx.abs() < 1.2 && dy.abs() < 2.5, "{a:?} {s:?} jumps by {dx:.1}, {dy:.1} px at {:.2} s", i as f64 / 30.0);
                }
            }
        }
    }

    /// The one state that wants something from you looks the same on every icon, and like nothing else.
    #[test]
    fn asking_shows_an_amber_bubble() {
        let amber = |(w, px): (usize, Vec<[u8; 4]>)| {
            let near = |v: u8, c: f64| v.abs_diff((c * 255.0) as u8) < 12;
            let corner = |i: usize| i % w > w / 2 && i / w < 18;
            px.iter().enumerate().filter(|(i, p)| corner(*i) && near(p[2], AMBER.0) && near(p[1], AMBER.1) && near(p[0], AMBER.2)).count()
        };
        for a in AGENTS {
            for t in (0..42).map(|i| i as f64 / 30.0) {
                assert!(amber(frame(a, Scene::Alert, t)) > 30, "{a:?} has no bubble at {t:.2} s");
                for s in [Scene::Sleep, Scene::Work, Scene::Done(t / BEAT), Scene::Error(t / BEAT)] {
                    assert!(amber(frame(a, s, t)) < 5, "{a:?} looks like it asks while {s:?}");
                }
            }
        }
    }

    /// Between two spins the cube is the logo again, without a gap or a kink where it opened.
    #[test]
    fn the_cube_closes_into_the_logo() {
        let dark = |s: Scene, t: f64| {
            let (w, px) = frame(Agent::Cursor, s, t);
            // its lower end stands in its own light: compare what is above that
            px[..w * 28].iter().map(|p| p[3] > 230 && p[0] < 90).collect::<Vec<_>>()
        };
        let logo = dark(Scene::Done(1.0), 0.0);
        assert!(logo.iter().filter(|d| **d).count() > 60, "the arrow facet is missing");
        for t in [0.0, BEAT * 0.999, BEAT * 2.0] {
            let off = dark(Scene::Work, t).iter().zip(&logo).filter(|(a, b)| a != b).count();
            assert!(off <= 2, "{off} px differ from the logo at {t} s");
        }
    }

    /// Ticking stops when a flash is over, so its last frame must not depend on the clock, and
    /// done, error and idle must each look different there.
    #[test]
    fn finished_icons_hold_still_and_tell_their_state() {
        for a in AGENTS {
            let stills = [Scene::Sleep, Scene::Done(1.0), Scene::Error(1.0)].map(|s| {
                let f = frame(a, s, 1.0).1;
                assert!(f == frame(a, s, 2.345).1, "{a:?} {s:?} still moves");
                f
            });
            assert!(stills[0] != stills[1] && stills[0] != stills[2] && stills[1] != stills[2], "{a:?}: two end states look the same");
        }
    }

    /// Renders the README's showcase animations as raw BGRA frame streams:
    /// `MASCOT_SHOWCASE=dir cargo test showcase -- --ignored --nocapture`, then
    /// `tools/make_showcase_gifs.py dir assets/`.
    #[test]
    #[ignore]
    fn showcase() {
        use cairo::{Format, ImageSurface};
        let dir = std::path::PathBuf::from(std::env::var("MASCOT_SHOWCASE").expect("set MASCOT_SHOWCASE"));
        std::fs::create_dir_all(&dir).unwrap();
        const FPS: f64 = 20.0;
        let flash = DONE_FLASH.as_secs_f64();
        let agents = [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Antigravity];
        let slot = |a: Agent| if wide(a) { 45.0 } else { 30.0 };
        let render = |name: &str, (w, h): (i32, i32), frames: usize, paint: &dyn Fn(&Context, f64)| {
            let mut out = Vec::new();
            for f in 0..frames {
                let mut surf = ImageSurface::create(Format::ARgb32, w, h).unwrap();
                let cr = Context::new(&surf).unwrap();
                paint(&cr, f as f64 / FPS);
                drop(cr);
                surf.flush();
                out.extend_from_slice(&surf.data().unwrap());
            }
            std::fs::write(dir.join(format!("{name}-{w}x{h}-{frames}.raw")), out).unwrap();
        };
        let dot = |cr: &Context, x: f64, y: f64, (r, g, b): Rgb| {
            cr.set_source_rgb(0.067, 0.071, 0.086);
            cr.arc(x, y, 4.2, 0.0, TAU);
            let _ = cr.fill();
            cr.set_source_rgb(r, g, b);
            cr.arc(x, y, 2.8, 0.0, TAU);
            let _ = cr.fill();
        };

        // 1. the notch through a short story: everyone works, two ask for approval, results land
        let k = 2.5; // render scale: about the width the README shows it at
        let strip_w: f64 = agents.iter().map(|a| slot(*a)).sum::<f64>() + 8.0 * 3.0;
        let (pw, ph) = (28.0 + strip_w, 36.0);
        let (w, h) = (((pw + 40.0) * k) as i32, ((ph + 14.0) * k) as i32);
        render("notch", (w, h), 180, &|cr, t| {
            cr.set_source_rgb(0.17, 0.18, 0.2); // desktop
            let _ = cr.paint();
            cr.scale(k, k);
            let x0 = 20.0;
            rrect(cr, x0, -16.0, pw, ph + 16.0, 16.0);
            cr.set_source_rgb(0.067, 0.071, 0.086);
            let _ = cr.fill();
            let mut x = x0 + 14.0;
            for a in agents {
                let (scene, d) = match (t, a) {
                    (t, _) if t < 3.0 => (Scene::Work, None),
                    (t, Agent::Claude | Agent::Cursor) if t < 5.4 => (Scene::Alert, None),
                    (t, _) if t < 5.4 => (Scene::Work, None),
                    (t, Agent::Claude) if t < 6.6 => (Scene::Work, None),
                    (t, Agent::Claude) => (Scene::Done(((t - 6.6) / flash).min(1.0)), Some((0.24, 0.81, 0.56))),
                    (t, Agent::Antigravity) => (Scene::Error(((t - 5.4) / flash).min(1.0)), Some((0.94, 0.32, 0.32))),
                    (t, _) => (Scene::Done(((t - 5.4) / flash).min(1.0)), Some((0.24, 0.81, 0.56))),
                };
                let sw = slot(a);
                cr.save().unwrap();
                cr.translate(x, (ph - 30.0) / 2.0);
                draw(cr, sw, 30.0, a, scene, t);
                if let Some(c) = d {
                    dot(cr, sw - 3.0, 27.0, c);
                }
                cr.restore().unwrap();
                x += sw + 8.0;
            }
        });

        // 2. every icon in every state
        let (lw, cw, rh, top, k) = (150.0, 130.0, 80.0, 34.0, 2.0);
        let scenes = [(Scene::Work, "Working"), (Scene::Alert, "Approval"), (Scene::Done(0.0), "Done"), (Scene::Error(0.0), "Error"), (Scene::Sleep, "Idle")];
        let (w, h) = ((lw + cw * scenes.len() as f64) as i32, (top + rh * 4.0) as i32);
        render("icons", (w, h), (BEAT * 2.0 * FPS) as usize, &|cr, t| {
            cr.set_source_rgb(0.067, 0.071, 0.086);
            let _ = cr.paint();
            cr.select_font_face("sans-serif", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            cr.set_font_size(14.0);
            cr.set_source_rgb(0.54, 0.54, 0.58);
            for (c, (_, name)) in scenes.iter().enumerate() {
                let ext = cr.text_extents(name).unwrap();
                cr.move_to(lw + cw * c as f64 + (cw - ext.width()) / 2.0, 22.0);
                let _ = cr.show_text(name);
            }
            for (r, a) in agents.iter().enumerate() {
                let y = top + rh * r as f64;
                cr.set_source_rgb(0.9, 0.9, 0.92);
                cr.move_to(16.0, y + rh / 2.0 + 5.0);
                let _ = cr.show_text(a.label());
                cr.new_path(); // show_text leaves a current point
                for (c, (scene, _)) in scenes.iter().enumerate() {
                    let sw = slot(*a) * k;
                    // done / error play their flash once per loop, with the status dot the strip shows
                    let (scene, d) = match scene {
                        Scene::Done(_) => (Scene::Done((t / flash).min(1.0)), Some((0.24, 0.81, 0.56))),
                        Scene::Error(_) => (Scene::Error((t / flash).min(1.0)), Some((0.94, 0.32, 0.32))),
                        s => (*s, None),
                    };
                    cr.save().unwrap();
                    cr.translate(lw + cw * c as f64 + (cw - sw) / 2.0, y + (rh - 30.0 * k) / 2.0);
                    draw(cr, sw, 30.0 * k, *a, scene, t);
                    if let Some(c) = d {
                        cr.scale(k, k);
                        dot(cr, sw / k - 3.0, 27.0, c);
                    }
                    cr.restore().unwrap();
                }
            }
        });
        // 3. the repo's social preview (1280×640, one frame)
        render("preview", (1280, 640), 1, &|cr, _| {
            let bg = LinearGradient::new(0.0, 0.0, 0.0, 640.0);
            bg.add_color_stop_rgb(0.0, 0.13, 0.14, 0.17);
            bg.add_color_stop_rgb(1.0, 0.06, 0.065, 0.08);
            let _ = cr.set_source(&bg);
            let _ = cr.paint();
            // the pill, hanging from the top edge like on screen
            let k = 3.8;
            let (px, ph) = ((1280.0 - pw * k) / 2.0, ph * k);
            rrect(cr, px, -16.0 * k, pw * k, ph + 16.0 * k, 16.0 * k);
            cr.set_source_rgb(0.067, 0.071, 0.086);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
            let states = [(Scene::Work, None), (Scene::Done(1.0), Some((0.24, 0.81, 0.56))), (Scene::Alert, None), (Scene::Work, None)];
            let mut x = px + 14.0 * k;
            for (a, (scene, d)) in agents.into_iter().zip(states) {
                let sw = slot(a);
                cr.save().unwrap();
                cr.translate(x, (ph - 30.0 * k) / 2.0);
                cr.scale(k, k);
                draw(cr, sw, 30.0, a, scene, 0.3);
                if let Some(c) = d {
                    dot(cr, sw - 3.0, 27.0, c);
                }
                cr.restore().unwrap();
                x += (sw + 8.0) * k;
            }
            let centered = |cr: &Context, text: &str, y: f64, size: f64, bold: bool, (r, g, b): Rgb| {
                let weight = if bold { cairo::FontWeight::Bold } else { cairo::FontWeight::Normal };
                cr.select_font_face("sans-serif", cairo::FontSlant::Normal, weight);
                cr.set_font_size(size);
                let e = cr.text_extents(text).unwrap();
                cr.move_to((1280.0 - e.width()) / 2.0 - e.x_bearing(), y);
                cr.set_source_rgb(r, g, b);
                let _ = cr.show_text(text);
            };
            centered(cr, "ai-notch", 370.0, 96.0, true, (0.95, 0.95, 0.97));
            centered(cr, "A dynamic island for your AI coding agents on KDE Plasma 6 Wayland", 440.0, 32.0, false, (0.72, 0.72, 0.77));
            centered(cr, "Claude Code  ·  ChatGPT / Codex  ·  Grok Build  ·  Antigravity", 510.0, 26.0, false, (0.50, 0.50, 0.56));
        });
        eprintln!("wrote frames to {}", dir.display());
    }
}
