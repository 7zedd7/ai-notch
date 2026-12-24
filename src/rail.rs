//! Where the notch can be: anywhere along the rim of the screen, also bent around a corner. Only the arithmetic; the
//! widgets are in `daemon`.
use crate::config::Position::{self, Bottom, Left, Right, Top};

pub type Pair = (f64, f64);

/// Between two icons, and between the outer icons and the ends of the notch.
const GAP: f64 = 8.0;
pub const END: f64 = 14.0;
/// The notch when it says "No agents".
pub const EMPTY: Pair = (96.0, 32.0);
/// This close to the middle of its edge, a dragged notch snaps to it; and to the end of the edge, before it bends.
pub const SNAP: f64 = 12.0;

/// The outline of the notch: its body and, when it is bent around a corner, also the leg that goes up or down from there.
/// Both (width, height), both with one corner in that of the screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    pub body: Pair,
    pub leg: Pair,
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Shape {
    pub const fn straight(size: Pair) -> Shape {
        Shape { body: size, leg: (0.0, 0.0) }
    }

    pub fn bent(self) -> bool {
        self.leg.1 > self.body.1 && self.leg.0 < self.body.0
    }

    pub fn bounds(self) -> Pair {
        (self.body.0.max(self.leg.0), self.body.1.max(self.leg.1))
    }

    /// On the way to another shape: `t` from 0 to 1.
    pub fn to(self, other: Shape, t: f64) -> Shape {
        let mix = |a: Pair, b: Pair| (mix(a.0, b.0, t), mix(a.1, b.1, t));
        Shape { body: mix(self.body, other.body), leg: mix(self.leg, other.leg) }
    }

    /// In whole pixels, and without a leg that does not stick out.
    pub fn tidy(self) -> Shape {
        let round = |p: Pair| (p.0.round(), p.1.round());
        let s = Shape { body: round(self.body), leg: round(self.leg) };
        if s.bent() { s } else { Shape::straight(s.bounds()) }
    }
}

/// How the icons lie in the notch, and its outline around them.
#[derive(Clone, PartialEq, Debug)]
pub struct Coil {
    pub shape: Shape,
    /// The middle of each icon, as its distances from the two sides of the screen that meet in the corner.
    pub icons: Vec<Pair>,
}

/// Icons of these `widths`, all `size` high, with number `turn` right in a corner. Between two whole numbers: on the way
/// around it. `flat`: those before that one are along the top or the bottom, those after it along a side; else the other
/// way round. With the last (or first) icon in the corner the notch is straight.
pub fn coil(widths: &[f64], size: f64, turn: f64, flat: bool) -> Coil {
    let turn = turn.clamp(0.0, widths.len() as f64 - 1.0);
    let (from, to) = (at_corner(widths, size, turn.floor() as usize, flat), at_corner(widths, size, turn.ceil() as usize, flat));
    let t = turn.fract();
    let icons = from.icons.iter().zip(&to.icons).map(|(a, b)| (mix(a.0, b.0, t), mix(a.1, b.1, t))).collect();
    Coil { shape: from.shape.to(to.shape, t), icons }
}

fn at_corner(widths: &[f64], size: f64, k: usize, flat: bool) -> Coil {
    let last = widths.len() - 1;
    let all_flat = if k == last { flat } else { k == 0 && !flat };
    let all_upright = if k == last { !flat } else { k == 0 && flat };
    // as thick as an icon with a little space around it, upright as the widest one
    let (high, wide) = (size + 6.0, widths.iter().fold(0.0, |a, b| b.max(a)) + 6.0);
    let corner = (
        if all_flat { widths[k] / 2.0 + END } else { wide / 2.0 },
        if all_upright { size / 2.0 + END } else { high / 2.0 },
    );
    let mut shape = Shape { body: (wide, high), leg: (wide, high) };
    let icons = (0..=last).map(|i| {
        let (near, far) = (i.min(k), i.max(k));
        let at = if i == k {
            corner
        } else if (i < k) == flat {
            let between: f64 = widths[near + 1..far].iter().map(|w| w + GAP).sum();
            (corner.0 + widths[k] / 2.0 + GAP + between + widths[i] / 2.0, high / 2.0)
        } else {
            (wide / 2.0, corner.1 + (far - near) as f64 * (size + GAP))
        };
        if !all_upright && at.1 == high / 2.0 && (i == k || (i < k) == flat) {
            shape.body.0 = shape.body.0.max(at.0 + widths[i] / 2.0 + END);
        }
        if !all_flat && at.0 == wide / 2.0 && (i == k || (i < k) != flat) {
            shape.leg.1 = shape.leg.1.max(at.1 + size / 2.0 + END);
        }
        at
    });
    let icons = icons.collect();
    Coil { shape, icons }
}

pub fn upright(p: Position) -> bool {
    matches!(p, Left | Right)
}

/// The next corner clockwise names itself after the edge before it: `Top` is the top right one.
pub fn is_right(corner: Position) -> bool {
    matches!(corner, Top | Right)
}

pub fn is_bottom(corner: Position) -> bool {
    matches!(corner, Right | Bottom)
}

/// The corner nearest to a place (as in the config file), and whether that place is before it, going clockwise.
pub fn corner(on: Position, offset: i32) -> (Position, bool) {
    let ahead = (offset < 0) == matches!(on, Top | Right);
    let before = match on {
        Top => Left,
        Right => Top,
        Bottom => Right,
        Left => Bottom,
    };
    if ahead { (on, true) } else { (before, false) }
}

/// The edge that comes after a corner, clockwise.
fn next(corner: Position) -> Position {
    match corner {
        Top => Right,
        Right => Bottom,
        Bottom => Left,
        Left => Top,
    }
}

/// Which of `n` icons is in the corner (see `coil`) when the middle of the notch is so far from it, and `half` of it would
/// be from there to its end. None: it fits on its edge.
fn turn(n: usize, before: bool, distance: f64, half: f64) -> Option<f64> {
    let middle = (n.max(1) - 1) as f64 / 2.0;
    let out = middle * distance / half;
    (n > 1 && distance < half).then_some(if before { middle + out } else { middle - out })
}

/// A place as its way along the rim of a screen with this `area`, clockwise from the top left corner.
fn ring(on: Position, offset: i32, (w, h): Pair) -> f64 {
    let side = if upright(on) { h } else { w };
    let at = match offset {
        0 => side / 2.0,
        1.. => offset as f64,
        _ => side + offset as f64,
    };
    match on {
        Top => at,
        Right => w + at,
        Bottom => w + h + w - at,
        Left => w + h + w + h - at,
    }
}

/// Where a corner is on that way.
fn end(corner: Position, (w, h): Pair) -> f64 {
    match corner {
        Top => w,
        Right => w + h,
        Bottom => w + h + w,
        Left => 2.0 * (w + h),
    }
}

/// And back. Near the middle of an edge it is that.
pub fn place(ring: f64, (w, h): Pair) -> (Position, i32) {
    let ring = ring.rem_euclid(2.0 * (w + h));
    let (on, at) = match ring {
        r if r < w => (Top, r),
        r if r < w + h => (Right, r - w),
        r if r < w + h + w => (Bottom, w + h + w - r),
        r => (Left, 2.0 * (w + h) - r),
    };
    let side = if upright(on) { h } else { w };
    let offset = match at {
        at if (at - side / 2.0).abs() < SNAP => 0,
        at if at < side / 2.0 => (at.round() as i32).max(1),
        at => ((at - side).round() as i32).min(-1),
    };
    (on, offset)
}

/// The place on the rim for a pointer: the nearest one, but near a corner it glides around that instead of jumping.
pub fn nearest((x, y): Pair, (w, h): Pair) -> f64 {
    let (x, y) = (x.clamp(0.0, w), y.clamp(0.0, h));
    let (dx, dy) = (x.min(w - x), y.min(h - y));
    let on = match (dy < dx, x < w / 2.0, y < h / 2.0) {
        (true, _, true) => Top,
        (true, ..) => Bottom,
        (_, true, _) => Left,
        _ => Right,
    };
    let (far, near) = (dx.max(dy), dx.min(dy));
    let half = (if upright(on) { h } else { w }) / 2.0;
    // just as far as the pointer is, less the closer it is to the diagonal; but never so in the middle of the edge
    let glide = if far > near { (near / far).powi(2).min((half - far) / (half - near)) } else { 1.0 };
    let from_corner = far - near * glide;
    let after = if upright(on) { y < h / 2.0 } else { x < w / 2.0 }; // counted from the top, from the left
    let at = if after { from_corner } else { (if upright(on) { h } else { w }) - from_corner };
    match on {
        Top => at,
        Right => w + at,
        Bottom => w + h + w - at,
        Left => 2.0 * (w + h) - at,
    }
}

/// The space between the pill and the end of the screen's side that `offset` counts from; there, it keeps `margin`.
pub fn gap(offset: i32, pill: f64, side: f64, margin: f64) -> i32 {
    match (offset.unsigned_abs() as f64 - pill / 2.0).min(side - pill - margin) {
        gap if gap < margin + SNAP => margin as i32,
        gap => gap as i32,
    }
}

/// The icons of a notch and its place, as in the config file.
pub struct Strip {
    pub widths: Vec<f64>,
    pub size: f64,
    pub on: Position,
    pub offset: i32,
    pub margin: f64,
}

impl Strip {
    /// Straight, on this edge.
    fn line(&self, on: Position) -> Coil {
        match self.widths.len() {
            0 => Coil { shape: Shape::straight(EMPTY), icons: Vec::new() },
            n => coil(&self.widths, self.size, n as f64, !upright(on)),
        }
    }

    pub fn compact(&self, on: Position) -> Pair {
        self.line(on).shape.tidy().body
    }

    /// The corner it is bent around, or would be if dragged on; and whether its middle is before that, clockwise.
    pub fn corner(&self) -> (Position, bool) {
        corner(self.on, self.offset)
    }

    /// Bent around that corner, with icon number `turn` in it.
    pub fn bend(&self, turn: f64) -> Coil {
        coil(&self.widths, self.size, turn, !upright(self.corner().0))
    }

    /// From the middle of a straight notch of this size to the end of its edge, when it is right there.
    fn half(&self, (w, h): Pair, on: Position) -> f64 {
        (if upright(on) { h } else { w }) / 2.0 + self.margin
    }

    /// The outline for its place, and which icon is in the corner if that is close. `gliding`: also between two icons.
    pub fn wanted(&self, gliding: bool) -> (Shape, Option<f64>) {
        let straight = self.compact(self.on);
        let distance = self.offset.unsigned_abs() as f64;
        match turn(self.widths.len(), self.corner().1, distance, self.half(straight, self.on)).filter(|_| self.offset != 0) {
            Some(turn) if gliding => (self.bend(turn).shape, Some(turn)),
            Some(turn) => (self.bend(turn.round()).shape.tidy(), Some(turn.round())),
            None => (Shape::straight(straight), None),
        }
    }

    /// Where along the rim of the screen its middle is seen: near a corner its place is rounded to whole icons.
    /// `open`: the size of its drawer, if that is open.
    pub fn along(&self, area: Pair, open: Option<Pair>) -> f64 {
        if self.offset == 0 {
            return ring(self.on, 0, area);
        }
        let (corner, before) = self.corner();
        let half = |on| self.half(open.unwrap_or_else(|| self.compact(on)), on);
        let past = |by: f64| end(corner, area) + by;
        match self.wanted(false).1.filter(|_| open.is_none()) {
            Some(turn) => {
                let middle = (self.widths.len() - 1) as f64 / 2.0;
                let out = (middle - turn) / middle;
                past(out * half(if out > 0.0 { next(corner) } else { corner }))
            }
            None => {
                let far = (self.offset.unsigned_abs() as f64).max(half(self.on));
                past(if before { -far } else { far })
            }
        }
    }

    /// The place it takes when it is let go: resting in a corner or at the end of an edge it stays there also with an icon
    /// more or less.
    pub fn let_go(&self, area: Option<Pair>, open: Option<Pair>) -> (Position, i32) {
        let half = self.half(self.compact(self.on), self.on);
        let shown = open.map_or(half, |size| self.half(size, self.on));
        let bent = open.is_none() && self.wanted(false).0.bent();
        match area.filter(|_| bent) {
            Some(area) => place(self.along(area, open), area),
            None if self.offset != 0 && (self.offset.unsigned_abs() as f64) < shown + SNAP => (self.on, self.offset.signum() * (half * 0.85) as i32),
            None => (self.on, self.offset),
        }
    }

    /// Where on the screen the top left corner of an outline is. `cornered`: it is on both edges there.
    #[cfg_attr(unix, allow(dead_code))]
    pub fn seat(&self, shape: Shape, cornered: bool, area: Pair) -> Pair {
        let (w, h) = shape.tidy().bounds();
        let far = |at_end: bool, all: f64, len: f64| if at_end { all - len - self.margin } else { self.margin };
        if cornered {
            let corner = self.corner().0;
            return (far(is_right(corner), area.0, w), far(is_bottom(corner), area.1, h));
        }
        let (side, len) = if upright(self.on) { (area.1, h) } else { (area.0, w) };
        let start = match self.offset {
            0 => (side - len) / 2.0,
            offset => {
                let gap = gap(offset, len, side, self.margin) as f64;
                if offset > 0 { gap } else { side - len - gap }
            }
        };
        if upright(self.on) { (far(self.on == Right, area.0, w), start) } else { (start, far(self.on == Bottom, area.1, h)) }
    }

    /// The middle of each icon in a window of this size: with number `turn` in the corner, or straight and in the middle.
    pub fn icons(&self, turn: Option<f64>, (w, h): Pair) -> Vec<Pair> {
        let (coil, corner, (wide, high)) = match turn {
            Some(turn) => (self.bend(turn), self.corner().0, (w, h)),
            None => (self.line(self.on), self.on, self.compact(self.on)), // from the end that comes first at the next corner
        };
        let (left, top) = ((w - wide) / 2.0, (h - high) / 2.0);
        let place = |(x, y)| (left + if is_right(corner) { wide - x } else { x }, top + if is_bottom(corner) { high - y } else { y });
        coil.icons.into_iter().map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [f64; 4] = [60.0, 40.0, 40.0, 40.0];
    const AREA: Pair = (2560.0, 1400.0);

    fn size(widths: &[f64], icon: f64, flat: bool) -> Pair {
        coil(widths, icon, widths.len() as f64, flat).shape.tidy().body
    }

    #[test]
    fn straight_sizes() {
        assert_eq!(size(&[30.0], 30.0, true), (58.0, 36.0));
        assert_eq!(size(&[45.0, 30.0, 30.0, 30.0], 30.0, true), (187.0, 36.0)); // all four: still a small notch
        assert_eq!(size(&ALL, 40.0, true), (232.0, 46.0));
        // on a side edge: one icon per line, as wide as the widest one
        assert_eq!(size(&[30.0], 30.0, false), (36.0, 58.0));
        assert_eq!(size(&[45.0, 30.0, 30.0, 30.0], 30.0, false), (51.0, 172.0));
        assert_eq!(size(&ALL, 40.0, false), (66.0, 212.0));
    }

    #[test]
    fn it_bends_around_a_corner_icon_by_icon() {
        for flat in [true, false] {
            for i in 0..=30 {
                let c = coil(&ALL, 40.0, i as f64 / 10.0, flat);
                assert_eq!(c.shape.tidy().bent(), i != 0 && i != 30, "{i} {flat}");
                for ((x, y), w) in c.icons.iter().zip(ALL) {
                    let inside = |(a, b): Pair| x - w / 2.0 >= 0.0 && x + w / 2.0 <= a + 0.01 && y - 20.0 >= 0.0 && y + 20.0 <= b + 0.01;
                    let (body, leg) = (c.shape.body, c.shape.leg);
                    assert!(inside(body) || inside(leg) || (i % 10 != 0 && inside(c.shape.bounds())), "{i} {flat} {c:?}");
                }
                for (a, b) in c.icons.iter().zip(&c.icons[1..]) {
                    assert!((a.0 - b.0).abs() + (a.1 - b.1).abs() >= 45.0, "icons do not run into each other: {i} {flat} {c:?}");
                }
                let next = coil(&ALL, 40.0, (i as f64 + 0.1) / 10.0, flat);
                assert!(c.icons.iter().zip(&next.icons).all(|(a, b)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 2.0), "glides");
            }
        }
        let l = coil(&ALL, 40.0, 1.0, true).shape;
        assert_eq!((l.body.1, l.leg.0), (46.0, 66.0), "both arms are as thick as the straight notch is");
    }

    #[test]
    fn the_corner_is_found_from_both_sides() {
        assert_eq!((corner(Top, -50), corner(Right, 50)), ((Top, true), (Top, false)));
        assert_eq!((corner(Right, -50), corner(Bottom, -50)), ((Right, true), (Right, false)));
        assert_eq!((corner(Bottom, 50), corner(Left, -50)), ((Bottom, true), (Bottom, false)));
        assert_eq!((corner(Left, 50), corner(Top, 50)), ((Left, true), (Left, false)));
        assert!(is_right(Top) && !is_bottom(Top) && is_right(Right) && is_bottom(Right) && !is_right(Bottom) && !is_bottom(Left));
    }

    #[test]
    fn the_icons_turn_with_the_way() {
        assert_eq!((turn(4, true, 116.0, 116.0), turn(1, true, 1.0, 40.0), turn(0, true, 1.0, 40.0)), (None, None, None));
        assert_eq!((turn(4, true, 0.0, 116.0), turn(4, false, 0.0, 106.0)), (Some(1.5), Some(1.5)), "the same from both sides");
        assert!(turn(4, true, 115.0, 116.0).unwrap() > 2.9 && turn(4, false, 105.0, 106.0).unwrap() < 0.1);
    }

    #[test]
    fn around_the_whole_rim_and_back() {
        for (on, offset) in [(Top, 0), (Top, 300), (Top, -300), (Right, 1), (Right, -1), (Bottom, 700), (Bottom, -5), (Left, 0), (Left, 20), (Left, -20)] {
            assert_eq!(place(ring(on, offset, AREA), AREA), (on, offset));
        }
        for (on, offset) in [(Top, -30), (Right, -30), (Bottom, 30), (Left, 30), (Top, 30), (Right, 30), (Bottom, -30), (Left, -30)] {
            let (corner, before) = corner(on, offset);
            let from = end(corner, AREA) + if before { -30.0 } else { 30.0 };
            assert_eq!(place(from, AREA), (on, offset), "the nearest corner is as far as the offset says");
        }
        assert_eq!(place(-10.0, AREA), (Left, 10), "past the top left corner it goes on at the left edge");
        assert_eq!(place(1280.0 + 11.0, AREA), (Top, 0), "near the middle it snaps to that");
        assert_eq!(place(1280.0 + 12.0, AREA), (Top, -1268), "until dragged on; then the other end is nearer");
    }

    #[test]
    fn the_pointer_can_take_it_to_any_edge() {
        let at = |x, y| place(nearest((x, y), AREA), AREA);
        assert_eq!((at(500.0, 0.0), at(500.0, 60.0)), ((Top, 500), (Top, 499)), "pulled away from its edge it stays about there");
        assert_eq!((at(2550.0, 400.0), at(2550.0, 1000.0)), ((Right, 400), (Right, -400)));
        assert_eq!((at(500.0, 1390.0), at(3.0, 400.0)), ((Bottom, 500), (Left, 400)));
        assert_eq!((at(-40.0, 400.0), at(9999.0, 9999.0).0), ((Left, 400), Bottom));
        let way = |x: f64, y: f64| nearest((x, y), AREA);
        assert!((way(1281.0, 400.0) - way(1279.0, 400.0)).abs() < 5.0, "no jump in the middle, however far from the edge");
        // around each corner in a wide curve: always onwards, never a jump
        for (cx, cy) in [(200.0, 200.0), (2360.0, 200.0), (2360.0, 1200.0), (200.0, 1200.0)] {
            let mut last = None;
            for i in 0..=360 {
                let a = (i as f64).to_radians();
                let (x, y): Pair = (cx + 150.0 * a.cos(), cy + 150.0 * a.sin());
                let close = x.min(AREA.0 - x).min(y.min(AREA.1 - y)) < 120.0;
                let now = close.then(|| nearest((x, y), AREA));
                if let (Some(now), Some(last)) = (now, last) {
                    let step: f64 = now - last;
                    let around = 2.0 * (AREA.0 + AREA.1);
                    let step = (step + around / 2.0).rem_euclid(around) - around / 2.0;
                    assert!(step.abs() < 11.0, "{x} {y}: {step}");
                }
                last = now;
            }
        }
    }

    #[test]
    fn it_grows_around_its_place() {
        assert_eq!((gap(250, 100.0, 1000.0, 0.0), gap(-250, 100.0, 1000.0, 0.0)), (200, 200));
        assert_eq!(gap(250, 340.0, 1000.0, 0.0), 80);
        assert_eq!(gap(50, 340.0, 1000.0, 0.0), 0, "the drawer stays on the screen");
        assert_eq!((gap(61, 100.0, 1000.0, 0.0), gap(62, 100.0, 1000.0, 0.0)), (0, 12), "close to the end it snaps to that");
        assert_eq!(gap(50, 340.0, 1000.0, 6.0), 6, "with a margin it keeps that there too");
        assert_eq!(gap(2000, 100.0, 1000.0, 0.0), 900, "also on a smaller one than it was dragged on");
    }

    #[test]
    fn a_settled_notch_is_on_its_edge_with_all_icons_inside() {
        let widths = [45.0, 30.0, 30.0, 30.0];
        let area = (1280.0, 720.0);
        let settle = |widths: &[f64], on, offset, margin| {
            let strip = Strip { widths: widths.to_vec(), size: 30.0, on, offset, margin };
            let (shape, turn) = strip.wanted(false);
            let turn = turn.filter(|_| shape.bent());
            (shape, strip.seat(shape, turn.is_some(), area), strip.icons(turn, shape.bounds()))
        };
        for on in Position::ALL {
            for offset in [0, 300, -300, 3, -3, 40, -40, 5000] {
                for margin in [0.0, 6.0] {
                    let (shape, at, icons) = settle(&widths, on, offset, margin);
                    let (w, h) = shape.bounds();
                    let corner = if shape.bent() { corner(on, offset).0 } else { on };
                    let what = format!("{on:?} {offset} {margin}: {shape:?} at {at:?}");
                    let off = match on {
                        Top => at.1,
                        Left => at.0,
                        Bottom => area.1 - h - at.1,
                        Right => area.0 - w - at.0,
                    };
                    assert_eq!(off, margin, "{what}");
                    assert!(at.0 >= margin && at.1 >= margin && at.0 + w <= area.0 - margin && at.1 + h <= area.1 - margin, "{what}");
                    for (&(x, y), wide) in icons.iter().zip(widths) {
                        // measured from the corner, in the body or in the leg
                        let (x, y) = (if is_right(corner) { w - x } else { x }, if is_bottom(corner) { h - y } else { y });
                        let fits = |(a, b): Pair| x - wide / 2.0 >= 0.0 && x + wide / 2.0 <= a && y - 15.0 >= 0.0 && y + 15.0 <= b;
                        assert!(fits(shape.body) || fits(shape.leg), "{what}: icon at {x}, {y}");
                    }
                    assert_eq!(shape.bent(), offset != 0 && offset.abs() <= 40, "{what}");
                }
            }
        }
        let (shape, at, _) = settle(&[], Top, 10, 0.0);
        assert_eq!((shape, at.1), (Shape::straight(EMPTY), 0.0));
        // clockwise: the first icon is on the left at the top, on the right at the bottom
        let first = |on| settle(&widths, on, 0, 0.0).2[0];
        assert!(first(Top).0 < 60.0 && first(Bottom).0 > 60.0 && first(Right).1 < 60.0 && first(Left).1 > 60.0);
    }

    #[test]
    fn let_go_it_keeps_its_place_with_an_icon_more_or_less() {
        let strip = |on, offset| Strip { widths: vec![45.0, 30.0, 30.0], size: 30.0, on, offset, margin: 0.0 };
        assert_eq!(strip(Top, 400).let_go(Some(AREA), None), (Top, 400));
        assert_eq!(strip(Top, 0).let_go(Some(AREA), None), (Top, 0));
        let (on, offset) = strip(Top, -70).let_go(Some(AREA), None);
        assert_eq!((on, strip(on, offset).wanted(false).0.bent()), (Top, false), "at the end, but not around the corner");
        let bent = strip(Right, 5);
        assert!(bent.wanted(false).0.bent());
        let (on, offset) = bent.let_go(Some(AREA), None);
        assert_eq!(strip(on, offset).wanted(false), bent.wanted(false), "stays as it is seen");
        assert_eq!(strip(Top, 150).let_go(Some(AREA), Some((340.0, 120.0))).1, strip(Top, 80).let_go(Some(AREA), None).1, "the open drawer is at the end");
    }
}
