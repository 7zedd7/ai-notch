//! Claude Code's icon: a 2D robot (sprites prepared by `tools/make_claude_icons.py`) cut into arms, legs and body that
//! cairo moves separately. Its face is drawn live, so it can look around, and its body turns like the box it is.
use std::f64::consts::PI;

use cairo::{Context, Format, ImageSurface};

use crate::indicator::Rgb;
use crate::mascot::{BEAT, BLACK, Scene, WHITE, call_hop, dot, eye, fade, glow, hop, mix, rrect, seg, set, smooth, solid};

/// The pixels of the .png files next to them, as cairo has them: Windows would need a PNG library only for these two.
const WORKING: &[u8] = include_bytes!("../assets/claude/working.argb");
const APPROVAL: &[u8] = include_bytes!("../assets/claude/approval.argb");
const SPRITE: (i32, i32) = (123, 96);

/// Where the parts are in both sprites (sprite px: x, y, width, height), and the shoulders the arms turn around.
type Rect = (f64, f64, f64, f64);
const BODY: Rect = (18.0, 26.0, 87.0, 58.7);
const LEGS: [Rect; 4] = [(26.5, 83.0, 12.5, 13.0), (41.5, 83.0, 12.0, 13.0), (69.0, 83.0, 12.5, 13.0), (83.5, 83.0, 13.0, 13.0)];
const ARMS: [(Rect, (f64, f64)); 2] = [((0.0, 26.0, 19.0, 60.0), (17.0, 56.0)), ((104.0, 26.0, 19.0, 60.0), (106.0, 56.0))];
/// The body without its soft edge, and the screen its face is on.
const FRONT: Rect = (19.5, 27.3, 84.0, 56.9);
const SCREEN: Rect = (30.2, 37.6, 63.2, 29.8);
const MIDDLE: f64 = 61.5;
/// Sprite px to icon height. It fills a slot half as wide again as it is high, claws included.
const SCALE: f64 = 0.0111;

const CLAY: Rgb = (0.88, 0.47, 0.35);
const BROWN: Rgb = (0.27, 0.11, 0.10);

/// One claw comes down (s): five keys and a carriage return are a line of text.
const TAP: f64 = BEAT / 6.0;

fn sprite(pixels: &[u8]) -> ImageSurface {
    ImageSurface::create_for_data(pixels.to_vec(), Format::ARgb32, SPRITE.0, SPRITE.1, SPRITE.0 * 4).expect("bundled Claude sprite has this size")
}

thread_local! {
    /// working (claws down), approval (claws up)
    static SPRITES: [ImageSurface; 2] = [sprite(WORKING), sprite(APPROVAL)];
}

/// Draws one part of a sprite.
fn part(cr: &Context, sprite: &ImageSurface, (x, y, w, h): Rect) {
    let _ = cr.set_source_surface(sprite, 0.0, 0.0);
    cr.rectangle(x, y, w, h);
    let _ = cr.fill();
}

/// Draws Claude playing `scene` at `t` seconds, in `mascot`'s units.
pub fn draw(cr: &Context, scene: Scene, t: f64) {
    let beat = t / TAP;
    let (mut up, mut squash, mut tilt, mut look) = (0.0, 1.0, 0.0, (0.0, 0.0));
    // `yaw`: how far it has turned to its side; `flip`: how far it has tipped onto its head; `sit`: legs pulled in (px)
    let (mut yaw, mut flip, mut sit) = (0.0f64, 0.0, 0.0);
    // how far each arm is up from the way its sprite holds it, whether that is with the claws up, and each leg's lift (px)
    let (mut arms, mut claws_up, mut legs) = ([0.0; 2], false, [0.0; 4]);
    match scene {
        Scene::Work => {
            // it types like a typewriter: a notch further with every key, then a hop back to the start of the line
            let (key, p) = (beat as i64 % 6, beat.fract());
            let step = if key < 5 { key as f64 + smooth(seg(p, 0.0, 0.5)) } else { 5.0 * (1.0 - smooth(p)) };
            look = (step / 2.5 - 1.0, 0.35);
            (yaw, tilt) = (0.42 * look.0, 0.05 * look.0);
            up = if key < 5 { 0.05 } else { 0.085 } * hop(p);
            squash = 1.0 - 0.10 * (1.0 - hop(p)).powi(4);
            for (i, arm) in arms.iter_mut().enumerate() {
                // its claws take turns: each comes up slowly and hits fast
                let q = ((beat + i as f64) / 2.0).fract();
                *arm = 0.12 + 1.12 * if q < 0.6 { smooth(q / 0.6) } else { 1.0 - ((q - 0.6) / 0.4).powi(2) };
            }
            for (i, leg) in legs.iter_mut().enumerate() {
                *leg = if (i as i64 + key) % 2 == 0 { hop(p) * 6.0 } else { 0.0 };
            }
        }
        Scene::Alert => {
            let (j, wave) = (call_hop(t), (t * PI * 6.0 / BEAT).sin());
            (up, squash, yaw) = (0.09 * j, 0.97 + 0.06 * j, -0.12);
            (arms, claws_up) = ([0.05 + 0.34 * wave, 0.05 - 0.22 * wave], true);
        }
        Scene::Done(p) => {
            let j = hop(p / 0.55);
            up = 0.12 * j + 0.04 * hop((p - 0.55) / 0.3);
            squash = 1.0 + 0.06 * j - 0.08 * hop(seg(p, 0.55, 0.75));
            claws_up = p < 0.8;
            arms = [if claws_up { (p * 10.0 * PI).sin() * 0.25 } else { 0.05 + 0.25 * (1.0 - seg(p, 0.8, 1.0)) }; 2];
        }
        Scene::Error(p) => {
            // over it goes; its legs kick a little longer
            flip = smooth(seg(p, 0.0, 0.38));
            up = 0.12 * hop(p / 0.38) + 0.03 * hop((p - 0.38) / 0.2);
            arms = [0.5; 2];
            for (i, leg) in legs.iter_mut().enumerate() {
                *leg = (p * 55.0 + i as f64 * 1.7).sin() * 3.0 * (1.0 - p);
            }
        }
        Scene::Sleep => (sit, arms) = (8.5, [-0.10; 2]),
    }
    if scene == Scene::Work {
        sparks(cr, beat);
    }
    let (sin, cos) = yaw.sin_cos();
    let deep = 26.0 * sin; // how much of its side is in view
    cr.save().ok();
    cr.translate(0.0, 0.98 - up);
    cr.rotate(tilt);
    if flip > 0.0 {
        let k = 1.0 - 0.33 * hop(flip); // upright on its side it would not fit
        cr.translate(0.0, -0.40);
        cr.rotate(flip * PI);
        cr.scale(k, k);
        cr.translate(0.0, 0.40);
    }
    cr.scale(SCALE * (1.5 - 0.5 * squash), SCALE * squash);
    cr.translate(-MIDDLE, -96.0 + sit);
    SPRITES.with(|[down, raised]| {
        for (leg, lift) in LEGS.into_iter().zip(legs) {
            cr.save().ok();
            cr.translate(0.0, -lift - sit);
            part(cr, down, leg);
            cr.restore().ok();
        }
        let arm = |i: usize| {
            let (rect, shoulder) = ARMS[i];
            // a raised arm comes towards you, so it looks shorter
            let k = if claws_up { 1.0 } else { 1.0 - 0.16 * arms[i].max(0.0) };
            cr.save().ok();
            cr.translate(MIDDLE + (shoulder.0 - MIDDLE) * cos - deep * 0.2, shoulder.1);
            cr.rotate(if i == 0 { arms[i] } else { -arms[i] });
            cr.scale(k, k);
            cr.translate(-shoulder.0, -shoulder.1);
            part(cr, if claws_up { raised } else { down }, rect);
            cr.restore().ok();
        };
        let (x, y, w, h) = FRONT;
        let left = MIDDLE + deep / 2.0 - w * cos / 2.0;
        let far = if yaw > 0.0 { 1 } else { 0 };
        arm(far);
        if deep.abs() > 0.3 {
            rrect(cr, left.min(left - deep), y, w * cos + deep.abs(), h, 8.0);
            solid(cr, (y, y + h), mix(CLAY, BLACK, 0.36), 1.8);
        }
        arm(1 - far);
        // its front gets narrower as it turns away
        cr.translate(left, 0.0);
        cr.scale(cos, 1.0);
        cr.translate(-x, 0.0);
        part(cr, down, BODY);
    });
    let (x, y, w, h) = FRONT;
    rrect(cr, x, y, w, h, 8.0);
    fade(cr, (0.0, y), (0.0, y + h), &[(0.0, WHITE, 0.26), (0.35, WHITE, 0.0), (0.62, BLACK, 0.0), (1.0, (0.35, 0.05, 0.05), 0.42)]);
    let _ = cr.fill();
    // the screen is drawn over the sprite's own face
    let (x, y, w, h) = SCREEN;
    rrect(cr, x, y, w, h, 6.0);
    fade(cr, (32.0, 38.0), (84.0, 68.0), &[(0.0, (0.97, 0.64, 0.49), 1.0), (0.5, (0.92, 0.54, 0.41), 1.0), (1.0, (0.86, 0.46, 0.34), 1.0)]);
    let _ = cr.fill_preserve();
    fade(cr, (0.0, y), (0.0, y + h), &[(0.0, (0.46, 0.16, 0.12), 0.95), (1.0, (0.66, 0.28, 0.20), 0.85)]);
    cr.set_line_width(2.4);
    let _ = cr.stroke();
    for side in [-17.5, 17.5] {
        eye(cr, (x + w / 2.0 + look.0 * 6.0 + side, 52.0 + look.1 * 3.0), 15.0, scene, t, BROWN, Some((1.0, 0.86, 0.76)));
    }
    set(cr, BROWN, 1.0);
    match scene {
        Scene::Alert => dot(cr, (x + w / 2.0, 60.0), 4.3), // "oh!"
        Scene::Done(_) => {
            cr.arc(x + w / 2.0, 55.5, 6.0, 0.0, PI);
            let _ = cr.fill();
        }
        _ => {}
    }
    cr.restore().ok();
}

/// Its "…", one dot jumping with every key, and the sparks where a claw comes down.
fn sparks(cr: &Context, beat: f64) {
    for i in 0..3 {
        let lift = hop(((beat - i as f64) / 3.0).rem_euclid(1.0) / 0.45);
        let at = (0.30 + 0.125 * i as f64, 0.115 - 0.085 * lift);
        glow(cr, at, 0.10, (1.0, 0.72, 0.55), 0.55 * lift);
        set(cr, mix((0.95, 0.63, 0.48), (1.0, 0.93, 0.82), lift), 0.6 + 0.4 * lift);
        dot(cr, at, 0.045);
    }
    for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
        let q = (beat + i as f64) % 2.0;
        if q < 1.0 {
            set(cr, (1.0, 0.86, 0.62), 1.0 - q);
            for (far, high) in [(0.02, 0.24), (0.11, 0.15)] {
                dot(cr, (side * (0.60 + far * q), 0.93 - high * (1.0 - (1.0 - q).powi(3)) + 0.10 * q * q), 0.035);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use gtk::gdk_pixbuf::Pixbuf;

    use super::*;

    #[test]
    fn sprites_are_their_pngs_and_have_clear_backgrounds() {
        for (pixels, png) in [(WORKING, "working.png"), (APPROVAL, "approval.png")] {
            let file = Pixbuf::from_file(format!("{}/assets/claude/{png}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert_eq!((file.width(), file.height()), SPRITE);
            let (w, h, stride, px) = (SPRITE.0 as usize, SPRITE.1 as usize, file.rowstride() as usize, file.read_pixel_bytes());
            for (i, own) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let [r, g, b, a] = px[i / w * stride + i % w * 4..][..4].try_into().unwrap();
                let over = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
                assert_eq!(*own, [over(b), over(g), over(r), a], "{png}, pixel {i}");
            }
            // the corners are transparent: no leftover background behind the character
            for i in [0, w - 1, (h - 1) * w, h * w - 1] {
                assert_eq!(pixels[i * 4 + 3], 0);
            }
        }
    }
}
