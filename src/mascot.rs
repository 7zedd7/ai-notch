//! Agent icons. Claude is three 2D sprites moved with cairo (`claude.rs`); ChatGPT, when the
//! ChatGPT app has a pet downloaded, is an animated sprite-sheet pet (`pet.rs`); the rest are
//! vector marks animated with cairo:
//! Grok Build's (Cursor's) cube, Antigravity's rainbow arch, a terminal-faced bot for ChatGPT without a pet.
use std::f64::consts::{PI, TAU};
use std::time::Instant;

use gtk::cairo::{Context, LinearGradient};

use crate::state::{Agent, DONE_FLASH};
use crate::{claude, pet};

type Rgb = (f64, f64, f64);

/// Which scene a mascot plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    /// idle / done / error: one still frame (the notch never ticks while idle)
    Sleep,
    /// thinking / running a tool
    Work,
    /// waiting for the user's approval
    Alert,
    /// just finished / just failed: seconds since then, capped at DONE_FLASH (Claude plays these;
    /// the other icons show them as Sleep)
    Done(f64),
    Error(f64),
}

impl Scene {
    pub fn done(since: Instant) -> Scene {
        Scene::Done(since.elapsed().min(DONE_FLASH).as_secs_f64())
    }

    pub fn error(since: Instant) -> Scene {
        Scene::Error(since.elapsed().min(DONE_FLASH).as_secs_f64())
    }
}

/// Icons drawn from a wide image (Claude's sprites, sprite-sheet pets) get a wider slot.
pub fn wide(agent: Agent) -> bool {
    agent == Agent::Claude || pet::get(agent).is_some()
}

const BANG: Rgb = (1.0, 0.45, 0.10);

/// Vertical offset (fraction of the icon) for the scene: a work bob, or two quick hops then a rest.
fn hop(scene: Scene, t: f64, bob: f64) -> f64 {
    match scene {
        Scene::Sleep | Scene::Done(_) | Scene::Error(_) => 0.0,
        Scene::Work => (t * TAU / 1.2).sin() * bob,
        Scene::Alert => {
            let p = (t % 1.6) / 1.6;
            if p < 0.5 { -0.14 * (p / 0.5 * TAU).sin().abs() } else { 0.0 }
        }
    }
}

/// Draws `agent`'s icon playing `scene` at time `t` (seconds) into a w×h area.
pub fn draw(cr: &Context, w: f64, h: f64, agent: Agent, scene: Scene, t: f64) {
    if let Some(p) = pet::get(agent) {
        return p.draw(cr, w, h, scene, t);
    }
    if agent == Agent::Claude {
        return claude::draw(cr, w, h, scene, t);
    }
    let scene = if matches!(scene, Scene::Done(_) | Scene::Error(_)) { Scene::Sleep } else { scene };
    let s = w.min(h);
    cr.save().ok();
    // a unit square, centred; marks draw in 0..1
    cr.translate((w - s) / 2.0, (h - s) / 2.0);
    cr.scale(s, s);
    let t = if scene == Scene::Sleep { 0.0 } else { t };
    match agent {
        Agent::Cursor => cube(cr, scene, t),
        Agent::Antigravity => arch(cr, scene, t),
        Agent::Codex => bot(cr, scene, t),
        Agent::Claude | Agent::Custom => ring(cr, agent, scene, t), // Claude: unreachable, drawn above
    }
    if scene == Scene::Alert && (t % 1.6) / 1.6 < 0.75 {
        cr.set_source_rgb(BANG.0, BANG.1, BANG.2);
        cr.rectangle(0.88, 0.0, 0.1, 0.24);
        cr.rectangle(0.88, 0.31, 0.1, 0.1);
        let _ = cr.fill();
    }
    cr.restore().ok();
}

// ━━━━━━ Grok Build (a Cursor build on Linux): the hexagonal cube with its arrow facet ━━━━━━

fn poly(cr: &Context, pts: &[(f64, f64)]) {
    cr.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        cr.line_to(p.0, p.1);
    }
    cr.close_path();
}

fn cube(cr: &Context, scene: Scene, t: f64) {
    let dy = hop(scene, t, 0.04);
    // working: the cube rocks a little, like it is being nudged by the pointer
    let tilt = if scene == Scene::Work { (t * TAU / 1.2).sin() * 0.12 } else { 0.0 };
    cr.save().ok();
    cr.translate(0.5, 0.5 + dy);
    cr.rotate(tilt);
    cr.scale(0.82, 0.82);
    cr.translate(-0.5, -0.5);
    // inverted for the dark notch: a light cube with a dark facet
    let shell = if scene == Scene::Sleep { 0.70 } else { 0.94 };
    let hex = [(0.5, 0.047), (0.919, 0.279), (0.919, 0.733), (0.5, 0.965), (0.081, 0.733), (0.081, 0.279)];
    poly(cr, &hex);
    cr.set_source_rgb(shell, shell, shell);
    cr.set_line_join(gtk::cairo::LineJoin::Round);
    cr.set_line_width(0.08);
    let _ = cr.fill_preserve();
    let _ = cr.stroke();
    let facet = [(0.157, 0.285), (0.843, 0.279), (0.512, 0.884), (0.479, 0.884), (0.479, 0.471)];
    poly(cr, &facet);
    cr.set_source_rgb(0.067, 0.071, 0.086); // pill colour
    cr.set_line_width(0.03);
    let _ = cr.fill_preserve();
    let _ = cr.stroke();
    if scene == Scene::Work {
        // a highlight sweeping across the facet
        let p = (t % 1.4) / 1.4;
        let x = -0.2 + p * 1.4;
        poly(cr, &facet);
        cr.clip();
        let g = LinearGradient::new(x - 0.18, 0.0, x + 0.18, 0.0);
        g.add_color_stop_rgba(0.0, 0.55, 0.75, 1.0, 0.0);
        g.add_color_stop_rgba(0.5, 0.55, 0.75, 1.0, 0.75);
        g.add_color_stop_rgba(1.0, 0.55, 0.75, 1.0, 0.0);
        let _ = cr.set_source(&g);
        let _ = cr.paint();
    }
    cr.restore().ok();
}

// ━━━━━━ Antigravity: the rainbow arch, its colours flowing while it works ━━━━━━

fn arch_path(cr: &Context) {
    let k = 1.0 / 500.0;
    let c = |cr: &Context, a: [f64; 6]| cr.curve_to(a[0] * k, a[1] * k, a[2] * k, a[3] * k, a[4] * k, a[5] * k);
    cr.move_to(8.0 * k, 440.0 * k);
    c(cr, [95.0, 370.0, 140.0, 18.0, 250.0, 18.0]);
    c(cr, [360.0, 18.0, 405.0, 370.0, 492.0, 440.0]);
    c(cr, [505.0, 452.0, 488.0, 480.0, 455.0, 470.0]);
    c(cr, [395.0, 450.0, 335.0, 268.0, 250.0, 268.0]);
    c(cr, [165.0, 268.0, 105.0, 450.0, 45.0, 470.0]);
    c(cr, [12.0, 480.0, -5.0, 452.0, 8.0, 440.0]);
    cr.close_path();
}

fn arch(cr: &Context, scene: Scene, t: f64) {
    let dy = hop(scene, t, 0.0);
    let dim = if scene == Scene::Sleep { 0.6 } else { 1.0 };
    cr.save().ok();
    cr.translate(0.0, 0.02 + dy);
    arch_path(cr);
    cr.clip();
    cr.set_source_rgb(0.26 * dim, 0.53 * dim, 0.98 * dim);
    let _ = cr.paint();
    // the warm band across the top; while working the rainbow streams sideways through it
    // (one full cycle every 1.6 s), so the colours visibly flow over the arch
    let shift = if scene == Scene::Work { (t / 1.6).fract() * 1.2 } else { 0.0 };
    let hue = LinearGradient::new(0.2 - shift, 0.0, 1.4 - shift, 0.0);
    hue.set_extend(gtk::cairo::Extend::Repeat);
    let band = [(0.36, 0.78, 0.38), (0.86, 0.72, 0.28), (0.95, 0.36, 0.30), (0.62, 0.42, 0.82), (0.30, 0.60, 1.0)];
    for (k, (r, g, b)) in band.iter().chain(band.first()).enumerate() {
        hue.add_color_stop_rgb(k as f64 / band.len() as f64, r * dim, g * dim, b * dim);
    }
    let fade = LinearGradient::new(0.0, 0.05, 0.0, 0.62);
    fade.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 1.0);
    fade.add_color_stop_rgba(0.4, 0.0, 0.0, 0.0, 0.85);
    fade.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
    let _ = cr.set_source(&hue);
    let _ = cr.mask(&fade);
    // feet fade to a pale blue
    for x in [0.0, 1.0] {
        let g = gtk::cairo::RadialGradient::new(x, 0.97, 0.0, x, 0.97, 0.22);
        g.add_color_stop_rgba(0.0, 0.85 * dim, 0.91 * dim, 1.0 * dim, 0.95);
        g.add_color_stop_rgba(1.0, 0.85 * dim, 0.91 * dim, 1.0 * dim, 0.0);
        let _ = cr.set_source(&g);
        let _ = cr.paint();
    }
    cr.restore().ok();
}

// ━━━━━━ ChatGPT without a pet: a little blue bot with a terminal face ━━━━━━

fn rrect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn bot(cr: &Context, scene: Scene, t: f64) {
    let dim = if scene == Scene::Sleep { 0.65 } else { 1.0 };
    let blue = |k: f64| (0.32 * k * dim, 0.45 * k * dim, 1.0f64.min(0.98 * k) * dim);
    let (b0, b1) = (blue(1.15), blue(0.85));
    let fill = |cr: &Context, y0: f64, y1: f64| {
        let g = LinearGradient::new(0.0, y0, 0.0, y1);
        g.add_color_stop_rgb(0.0, b0.0, b0.1, b0.2);
        g.add_color_stop_rgb(1.0, b1.0, b1.1, b1.2);
        let _ = cr.set_source(&g);
        let _ = cr.fill();
    };
    let ink = if scene == Scene::Alert && (t * 6.0) % 1.0 < 0.5 { (1.0, 0.75, 0.3) } else { (0.55, 0.95, 1.0) };
    let dy = hop(scene, t, 0.025);
    let swing = if scene == Scene::Work { (t * TAU / 0.6).sin() } else { 0.0 };
    cr.save().ok();
    cr.translate(0.0, dy);
    cr.set_line_cap(gtk::cairo::LineCap::Round);
    cr.set_line_join(gtk::cairo::LineJoin::Round);

    // legs: step in turn while working
    for (x, lift) in [(0.38, swing.max(0.0)), (0.53, (-swing).max(0.0))] {
        rrect(cr, x, 0.84 - lift * 0.03, 0.09, 0.1, 0.035);
        fill(cr, 0.84, 0.94);
    }
    // arms: swing while working; the right one waves while asking for approval
    cr.set_line_width(0.08);
    // angle from straight down; the right arm goes up and waves while asking for approval
    let right = if scene == Scene::Alert { 2.5 + (t * TAU / 0.5).sin() * 0.35 } else { 0.5 - swing * 0.4 };
    for (sx, side, ang) in [(0.34, -1.0, 0.5 + swing * 0.4), (0.66, 1.0, right)] {
        cr.move_to(sx, 0.64);
        cr.line_to(sx + side * ang.sin() * 0.14, 0.64 + ang.cos() * 0.14);
        let (r, g, b) = blue(0.95);
        cr.set_source_rgb(r, g, b);
        let _ = cr.stroke();
    }
    // body with a chest light
    rrect(cr, 0.33, 0.57, 0.34, 0.29, 0.1);
    fill(cr, 0.57, 0.86);
    cr.set_source_rgba(ink.0, ink.1, ink.2, if scene == Scene::Sleep { 0.35 } else { 0.9 });
    cr.set_line_width(0.04);
    cr.move_to(0.45, 0.71);
    cr.line_to(0.55, 0.71);
    let _ = cr.stroke();
    // antenna: the tip glows while working
    cr.set_source_rgb(b1.0, b1.1, b1.2);
    cr.set_line_width(0.04);
    cr.move_to(0.5, 0.12);
    cr.line_to(0.5, 0.05);
    let _ = cr.stroke();
    let glow = if scene == Scene::Work { 0.6 + 0.4 * (t * TAU / 0.8).sin() } else { 0.0 };
    cr.arc(0.5, 0.045, 0.04, 0.0, TAU);
    if glow > 0.0 { cr.set_source_rgba(ink.0, ink.1, ink.2, glow) } else { cr.set_source_rgb(b0.0, b0.1, b0.2) }
    let _ = cr.fill();
    // head: rounded, with ear bolts
    for x in [0.11, 0.83] {
        rrect(cr, x, 0.27, 0.06, 0.14, 0.03);
        fill(cr, 0.27, 0.41);
    }
    rrect(cr, 0.15, 0.11, 0.7, 0.46, 0.17);
    fill(cr, 0.11, 0.57);
    // face screen
    rrect(cr, 0.23, 0.2, 0.54, 0.29, 0.09);
    cr.set_source_rgb(0.06, 0.08, 0.2);
    let _ = cr.fill();
    cr.set_source_rgb(ink.0, ink.1, ink.2);
    cr.set_line_width(0.055);
    match scene {
        Scene::Sleep | Scene::Done(_) | Scene::Error(_) => {
            // closed, smiling-asleep eyes
            for cx in [0.38, 0.62] {
                cr.arc(cx, 0.31, 0.06, 0.15 * PI, 0.85 * PI);
                let _ = cr.stroke();
            }
        }
        Scene::Alert => {
            for cx in [0.39, 0.61] {
                cr.arc(cx, 0.345, 0.045, 0.0, TAU);
                let _ = cr.fill();
            }
        }
        Scene::Work => {
            // ">_" prompt; the chevron nudges as it types and the cursor blinks
            let nx = ((t / 0.25) as i64 % 2) as f64 * 0.02;
            cr.move_to(0.33 + nx, 0.28);
            cr.line_to(0.41 + nx, 0.345);
            cr.line_to(0.33 + nx, 0.41);
            let _ = cr.stroke();
            if (t * 2.5) % 1.0 < 0.6 {
                cr.move_to(0.52, 0.41);
                cr.line_to(0.66, 0.41);
                let _ = cr.stroke();
            }
        }
    }
    cr.restore().ok();
}

/// Fallback for agents without a mark: a coloured ring that pulses while working.
fn ring(cr: &Context, agent: Agent, scene: Scene, t: f64) {
    let (r, g, b) = if agent == Agent::Claude { (0.85, 0.47, 0.34) } else { (0.655, 0.545, 0.980) };
    let pulse = if scene == Scene::Work { (t * TAU / 1.2).sin() * 0.04 } else { 0.0 };
    cr.set_source_rgb(r, g, b);
    cr.set_line_width(0.12);
    cr.arc(0.5, 0.5 + hop(scene, t, 0.0), 0.32 + pulse, 0.0, TAU);
    let _ = cr.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mascot_draws_every_scene() {
        let surf = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 24, 24).unwrap();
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
    fn hop_rests_and_returns() {
        assert_eq!(hop(Scene::Sleep, 5.0, 1.0), 0.0);
        assert_eq!(hop(Scene::Alert, 1.2, 0.0), 0.0); // resting part of the cycle
        assert!(hop(Scene::Alert, 0.2, 0.0) < 0.0); // mid-hop is above the rest line
    }

    /// Renders the README's showcase animations as raw BGRA frame streams:
    /// `MASCOT_SHOWCASE=dir cargo test showcase -- --ignored --nocapture`, then
    /// `tools/make_showcase_gifs.py dir assets/`.
    #[test]
    #[ignore]
    fn showcase() {
        use gtk::cairo::{Format, ImageSurface};
        let dir = std::path::PathBuf::from(std::env::var("MASCOT_SHOWCASE").expect("set MASCOT_SHOWCASE"));
        std::fs::create_dir_all(&dir).unwrap();
        const FPS: f64 = 20.0;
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
        let k = 3.0; // render scale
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
                    (t, Agent::Claude) => (Scene::Done((t - 6.6).min(0.7)), Some((0.24, 0.81, 0.56))),
                    (t, Agent::Antigravity) if t < 6.6 => (Scene::Error((t - 5.4).min(0.7)), Some((0.94, 0.32, 0.32))),
                    (_, Agent::Antigravity) => (Scene::Sleep, Some((0.94, 0.32, 0.32))),
                    _ => (Scene::Sleep, Some((0.24, 0.81, 0.56))),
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
        render("icons", (w, h), 96, &|cr, t| {
            cr.set_source_rgb(0.067, 0.071, 0.086);
            let _ = cr.paint();
            cr.select_font_face("sans-serif", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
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
                    // done / error replay their 0.7 s flash every 2 s; the others get the status dot the strip shows
                    let (scene, d) = match scene {
                        Scene::Done(_) => (Scene::Done((t % 2.0).min(0.7)), Some((0.24, 0.81, 0.56))),
                        Scene::Error(_) => (Scene::Error((t % 2.0).min(0.7)), Some((0.94, 0.32, 0.32))),
                        s => (*s, None),
                    };
                    cr.save().unwrap();
                    cr.translate(lw + cw * c as f64 + (cw - sw) / 2.0, y + (rh - 30.0 * k) / 2.0);
                    draw(cr, sw, 30.0 * k, *a, scene, t);
                    if let Some(c) = d.filter(|_| *a != Agent::Claude) {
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
            let states = [(Scene::Work, None), (Scene::Sleep, Some((0.24, 0.81, 0.56))), (Scene::Alert, None), (Scene::Work, None)];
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
                let weight = if bold { gtk::cairo::FontWeight::Bold } else { gtk::cairo::FontWeight::Normal };
                cr.select_font_face("sans-serif", gtk::cairo::FontSlant::Normal, weight);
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
