//! Claude Code's icon: three 2D sprites (working / approval / idle, prepared by
//! `tools/make_claude_icons.py`) moved with light cairo motion. Nothing here runs while idle:
//! idle is one still, dimmed frame.
use std::f64::consts::{PI, TAU};

use gtk::cairo::{Context, ImageSurface, RadialGradient};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::{gio, glib};

use crate::mascot::Scene;
use crate::pet;
use crate::state::DONE_FLASH;

const WORKING: &[u8] = include_bytes!("../assets/claude/working.png");
const APPROVAL: &[u8] = include_bytes!("../assets/claude/approval.png");
const IDLE: &[u8] = include_bytes!("../assets/claude/idle.png");

type Rgb = (f64, f64, f64);
const TERRACOTTA: Rgb = (0.88, 0.48, 0.37);
const AMBER: Rgb = (1.0, 0.62, 0.15);
const GREEN: Rgb = (0.24, 0.81, 0.56);
const RED: Rgb = (0.95, 0.30, 0.32);

/// Where the working sprite's "..." sits (sprite px); the prep script clears it and we animate it.
const DOTS: [(f64, f64); 3] = [(87.0, 18.0), (97.0, 18.0), (108.0, 18.0)];
/// One hop of the working scuttle, and one sweep of the typing wave (s).
const HOP: f64 = 0.5;
const WAVE: f64 = 0.9;

/// The "..." as a typing wave: each dot in turn lifts and lights up, in sprite coordinates.
fn typing_dots(cr: &Context, t: f64) {
    for (i, (x, y)) in DOTS.into_iter().enumerate() {
        let p = (t / WAVE - i as f64 * 0.2).rem_euclid(1.0);
        let lift = if p < 0.4 { (p / 0.4 * PI).sin() } else { 0.0 };
        let y = y - lift * 4.0;
        glow(cr, (x, y), 7.0, (1.0, 0.72, 0.55), 0.25 + 0.45 * lift);
        cr.set_source_rgba(0.95, 0.63, 0.48, 0.55 + 0.45 * lift);
        cr.arc(x, y, 3.8, 0.0, TAU);
        let _ = cr.fill();
        cr.set_source_rgba(1.0, 0.89, 0.76, 0.55 + 0.45 * lift);
        cr.arc(x, y, 2.4, 0.0, TAU);
        let _ = cr.fill();
    }
}

fn decode(png: &'static [u8]) -> ImageSurface {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(png));
    let pixbuf = Pixbuf::from_stream(&stream, gio::Cancellable::NONE).expect("bundled Claude sprite is a PNG");
    pet::to_surface(&pixbuf).expect("cairo surface")
}

thread_local! {
    /// working, approval, idle
    static SPRITES: [ImageSurface; 3] = [decode(WORKING), decode(APPROVAL), decode(IDLE)];
}

/// A soft round glow of colour `c` around (x, y).
fn glow(cr: &Context, (x, y): (f64, f64), r: f64, c: Rgb, alpha: f64) {
    let g = RadialGradient::new(x, y, 0.0, x, y, r);
    g.add_color_stop_rgba(0.0, c.0, c.1, c.2, alpha);
    g.add_color_stop_rgba(1.0, c.0, c.1, c.2, 0.0);
    let _ = cr.set_source(&g);
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

fn ring(cr: &Context, (x, y): (f64, f64), r: f64, width: f64, c: Rgb, alpha: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, alpha);
    cr.set_line_width(width);
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.stroke();
}

fn ease_out(p: f64) -> f64 {
    1.0 - (1.0 - p).powi(3)
}

/// Draws Claude playing `scene` at `t` seconds (frame clock), fitted and centred in w×h.
pub fn draw(cr: &Context, w: f64, h: f64, scene: Scene, t: f64) {
    SPRITES.with(|sprites| {
        let f = &sprites[match scene {
            Scene::Alert => 1,
            Scene::Sleep => 2,
            _ => 0,
        }];
        let (fw, fh) = (f.width() as f64, f.height() as f64);
        // 0.9: headroom so hops never clip the top
        let s = (w / fw).min(h * 0.9 / fh);
        let (sw, sh) = (fw * s, fh * s);
        // the body is the lower part of the sprite (the top holds the "...", "!" or "zZ")
        let body = (w / 2.0, h - sh * 0.38);
        let r = sh * 0.5;
        let flash = DONE_FLASH.as_secs_f64();
        let (mut dx, mut dy, mut tilt, mut alpha, mut squash) = (0.0, 0.0, 0.0, 1.0, 1.0);
        let mut tint = None;
        match scene {
            Scene::Sleep => alpha = 0.75,
            Scene::Work => {
                // a busy little scuttle: quick hops that squash on landing, shuffling side to side,
                // leaning into each step; the glow behind it beats with the hops
                let hop = (t * PI / HOP).sin().abs();
                dy = -hop * h * 0.08;
                squash = 1.0 - 0.08 * (1.0 - hop).powi(6);
                dx = (t * TAU / (HOP * 4.0)).sin() * w * 0.05;
                tilt = (t * TAU / (HOP * 4.0)).cos() * 0.07;
                glow(cr, body, r * 1.15, TERRACOTTA, 0.22 + 0.22 * hop);
            }
            Scene::Alert => {
                // two quick hops, then a rest; an amber glow and a ring pulsing outwards
                let p = (t % 1.2) / 1.2;
                dy = if p < 0.5 { -(p / 0.5 * TAU).sin().abs() * h * 0.09 } else { 0.0 };
                glow(cr, body, r * 1.1, AMBER, 0.35);
                let q = (t % 1.0) / 1.0;
                ring(cr, body, r * (0.75 + 0.3 * ease_out(q)), sh * 0.05, AMBER, (1.0 - q) * 0.85);
            }
            Scene::Done(age) => {
                let p = (age / flash).clamp(0.0, 1.0);
                dy = -(p * PI).sin() * h * 0.1;
                if p < 1.0 {
                    ring(cr, body, r * (0.55 + 0.5 * ease_out(p)), sh * 0.06 * (1.0 - 0.5 * p), GREEN, (1.0 - p) * 0.9);
                }
            }
            Scene::Error(age) => {
                let p = (age / flash).clamp(0.0, 1.0);
                dx = (age * 40.0).sin() * w * 0.06 * (1.0 - p);
                glow(cr, body, r * 1.1, RED, 0.25);
                ring(cr, body, r * 0.85, sh * 0.04, RED, 0.45);
                tint = Some(RED);
            }
        }
        cr.save().ok();
        // tilt around the feet, so the sway looks like a rock, not a spin
        cr.translate(w / 2.0 + dx, h + dy);
        cr.rotate(tilt);
        // squash from the feet: a little wider and shorter as it lands
        cr.scale(2.0 - squash, squash);
        cr.translate(-sw / 2.0, -sh);
        cr.scale(s, s);
        let _ = cr.set_source_surface(f, 0.0, 0.0);
        let _ = cr.paint_with_alpha(alpha);
        if scene == Scene::Work {
            typing_dots(cr, t);
        }
        if let Some(c) = tint {
            // tint only the character's own pixels
            cr.set_source_rgba(c.0, c.1, c.2, 0.35);
            let _ = cr.mask_surface(f, 0.0, 0.0);
        }
        cr.restore().ok();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_share_one_size_and_have_clear_backgrounds() {
        let size = |png| {
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(png));
            let p = Pixbuf::from_stream(&stream, gio::Cancellable::NONE).unwrap();
            let (w, h, stride) = (p.width() as usize, p.height() as usize, p.rowstride() as usize);
            let px = p.read_pixel_bytes();
            // the corners are transparent: no leftover background behind the character
            for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                assert_eq!(px[y * stride + x * 4 + 3], 0);
            }
            (w, h)
        };
        assert_eq!(size(WORKING), size(APPROVAL));
        assert_eq!(size(WORKING), size(IDLE));
        let surf = ImageSurface::create(gtk::cairo::Format::ARgb32, 45, 30).unwrap();
        let cr = Context::new(&surf).unwrap();
        for s in [Scene::Sleep, Scene::Work, Scene::Alert, Scene::Done(0.0), Scene::Done(0.7), Scene::Error(0.35)] {
            draw(&cr, 45.0, 30.0, s, 1.234);
        }
    }
}
