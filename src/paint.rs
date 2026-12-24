//! The body of the notch and what goes on top of its icons, drawn with cairo. On Linux GTK draws the straight one.
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;

use cairo::{Context, Format, ImageSurface, Matrix, Operator};

use crate::config::Position;
use crate::mascot::{BLEED, Scene};
use crate::rail::{self, Pair, Shape};
use crate::state::{Op, State};

/// How round the corners away from the edge of the screen are, at least.
const FAR: f64 = 16.0;

/// Fills the body and draws the line around it. `path`: its outline, how far in (px), and whether it is for the line.
fn body(cr: &Context, near: f64, dark: bool, path: impl Fn(&Context, bool)) {
    let (fill, line) = if dark { (0.92, (1.0, 1.0, 1.0, 0.09)) } else { (0.6, (0.2, 0.204, 0.216, 0.64)) };
    path(cr, false);
    cr.set_source_rgba(0.067, 0.071, 0.086, fill);
    let _ = cr.fill();
    let inset = if near > 0.0 { 0.5 } else { 0.0 }; // half of the line, on each side that has one
    cr.translate(inset, inset);
    path(cr, true);
    cr.set_source_rgba(line.0, line.1, line.2, line.3);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

/// A notch bent around `corner`, in a w×h area. `near`: how round it is where it touches the edges of the screen.
pub fn bent(cr: &Context, (w, h): Pair, corner: Position, shape: Shape, near: f64, dark: bool) {
    let (right, bottom) = (rail::is_right(corner), rail::is_bottom(corner));
    cr.save().ok();
    cr.translate(if right { w } else { 0.0 }, if bottom { h } else { 0.0 });
    cr.scale(if right { -1.0 } else { 1.0 }, if bottom { -1.0 } else { 1.0 });
    let less = if near > 0.0 { 1.0 } else { 0.5 };
    let inner = |p: Pair| (p.0 - less, p.1 - less);
    body(cr, near, dark, |cr, rim| {
        let shape = if rim { Shape { body: inner(shape.body), leg: inner(shape.leg) } } else { shape };
        outline(cr, shape, near, rim);
    });
    cr.restore().ok();
}

/// A straight one on this edge, that fills the w×h area.
#[cfg_attr(unix, allow(dead_code))]
pub fn straight(cr: &Context, (w, h): Pair, on: Position, near: f64, dark: bool) {
    // drawn as if it hung from the top
    let (turned, long, thick) = match on {
        Position::Top => (Matrix::identity(), w, h),
        Position::Bottom => (Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, h), w, h),
        Position::Left => (Matrix::new(0.0, 1.0, 1.0, 0.0, 0.0, 0.0), h, w),
        Position::Right => (Matrix::new(0.0, 1.0, -1.0, 0.0, w, 0.0), h, w),
    };
    cr.save().ok();
    cr.transform(turned);
    body(cr, near, dark, |cr, rim| {
        let far = near.max(FAR);
        let fit = (thick / (near + far)).min(1.0); // as in CSS
        let less = if rim { 0.5 } else { 0.0 };
        let (near, far) = ((near * fit - less).max(0.0), far * fit - less);
        let (left, right, low) = if !rim || near > 0.0 { (0.0, long - 2.0 * less, thick - 2.0 * less) } else { (0.5, long - 0.5, thick - 0.5) };
        if near > 0.0 {
            cr.arc(left + near, near, near, PI, -FRAC_PI_2);
            cr.arc(right - near, near, near, -FRAC_PI_2, 0.0);
        } else {
            cr.move_to(right, 0.0);
        }
        cr.arc(right - far, low - far, far, 0.0, FRAC_PI_2);
        cr.arc(left + far, low - far, far, FRAC_PI_2, PI);
        if near > 0.0 || !rim {
            if near == 0.0 {
                cr.line_to(left, 0.0);
            }
            cr.close_path();
        } else {
            cr.line_to(left, 0.0);
        }
    });
    cr.restore().ok();
}

/// The outline of a notch in the top left corner; in the others it is mirrored. Its corners are like in `corners`.
/// `rim`: only where it borders the desktop.
fn outline(cr: &Context, Shape { body: (a, p), leg: (q, b) }: Shape, near: f64, rim: bool) {
    let arm = |len: f64| (len / 2.0).max(0.0);
    let far = near.max(FAR);
    // where the two at an end are too big for it, both get smaller, as in CSS
    let fit = |r: f64, thick: f64, len: f64| (r * (thick / (near + far)).min(1.0)).min(arm(len));
    let (near1, far1, near2, far2) = (fit(near, p, a - q), fit(far, p, a - q), fit(near, q, b - p), fit(far, q, b - p));
    let inner = arm(a - q).min(arm(b - p)).min(12.0);
    if near > 0.0 {
        let r = fit(near, p, f64::MAX);
        cr.arc(r, r, r, PI, -FRAC_PI_2);
        cr.arc(a - near1, near1, near1, -FRAC_PI_2, 0.0);
    } else {
        cr.move_to(a, 0.0);
    }
    cr.arc(a - far1, p - far1, far1, 0.0, FRAC_PI_2);
    cr.arc_negative(q + inner, p + inner, inner, -FRAC_PI_2, -PI);
    cr.arc(q - far2, b - far2, far2, 0.0, FRAC_PI_2);
    if near > 0.0 {
        cr.arc(near2, b - near2, near2, FRAC_PI_2, PI);
        cr.close_path();
    } else {
        cr.line_to(0.0, b);
        if !rim {
            cr.line_to(0.0, 0.0);
        }
    }
}

/// Mascot scene: typing while working, jumping while it waits for approval, a short done / error
/// flash, asleep otherwise. `since`: when that state began.
pub fn scene_for(op: Op, since: Instant) -> Scene {
    match op {
        Op::Approval => Scene::Alert,
        Op::Done => Scene::done(since),
        Op::Error => Scene::error(since),
        Op::Idle => Scene::Sleep,
        _ => Scene::Work,
    }
}

/// A strip icon's scene: approval first, then working, then a fresh done / error.
pub fn strip_scene(live: bool, status: Option<State>, since: Option<Instant>) -> Scene {
    let since = since.unwrap_or_else(Instant::now);
    match (live, status) {
        (_, Some(State::NeedsApproval)) => Scene::Alert,
        (true, _) => Scene::Work,
        (_, Some(State::Done)) => Scene::done(since),
        (_, Some(State::Error)) => Scene::error(since),
        _ => Scene::Sleep,
    }
}

/// Status dot colour on a compact-pill icon.
fn dot_color(st: State) -> (f64, f64, f64) {
    match st {
        State::NeedsApproval => (0.96, 0.65, 0.14),
        State::Error => (0.94, 0.32, 0.32),
        _ => (0.24, 0.81, 0.56),
    }
}

/// A copy of an icon's `picture` (see `frames`) with a dot that tells its state.
pub fn dotted(picture: &ImageSurface, (width, size): (i32, i32), scale: f64, state: State) -> Option<ImageSurface> {
    let dotted = ImageSurface::create(Format::ARgb32, picture.width(), picture.height()).ok()?;
    dotted.set_device_scale(scale, scale);
    let cr = Context::new(&dotted).ok()?;
    let _ = cr.set_source_surface(picture, 0.0, 0.0);
    let _ = cr.paint();
    let (r, g, b) = dot_color(state);
    let (x, y) = ((width + BLEED) as f64 - 3.0, (size + BLEED) as f64 - 3.0);
    cr.set_operator(Operator::Clear); // cuts a ring out of the mark
    cr.arc(x, y, 4.2, 0.0, TAU);
    let _ = cr.fill();
    cr.set_operator(Operator::Over);
    cr.set_source_rgb(r, g, b);
    cr.arc(x, y, 2.8, 0.0, TAU);
    let _ = cr.fill();
    Some(dotted)
}
