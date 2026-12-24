//! The glass of the notch, for where the desktop does not make it: blurs, bends and colours a picture of what is behind,
//! by the same rules as our effect for KWin (`kwin-glass/glass.frag`).
use crate::rail::{Shape, is_bottom, is_right};
use crate::config::{Config, Position};

/// Pixels as cairo and Windows have them: blue, green, red and one that is not used.
type Pixels = [[u8; 4]];
type Rgb = [f32; 3];
/// Left, top, width, height.
type Area = [f32; 4];

/// Blurred by about this much (standard deviation in pixels): three times the average of the pixels around, which looks the
/// same as a real one and takes as long for a strong blur as for a weak one.
fn blurred(picture: &Pixels, (w, h): (usize, usize), much: f32) -> Vec<Rgb> {
    let mut now: Vec<Rgb> = picture.iter().map(|p| [p[2] as f32, p[1] as f32, p[0] as f32]).collect();
    let reach = (((4.0 * much * much + 1.0).sqrt() - 1.0) / 2.0).max(0.0);
    if reach < 0.05 || w == 0 || h == 0 {
        return now;
    }
    let mut next = now.clone();
    for _ in 0..3 {
        // along the rows, and turned: the second time that is along the columns
        for (long, lines) in [(w, h), (h, w)] {
            for line in 0..lines {
                smooth(&now[line * long..][..long], reach, |i, c| next[i * lines + line] = c);
            }
            std::mem::swap(&mut now, &mut next);
        }
    }
    now
}

/// The average of the pixels up to `reach` away, for each in a line. Its ends go on beyond it.
fn smooth(line: &[Rgb], reach: f32, mut put: impl FnMut(usize, Rgb)) {
    let (whole, part) = (reach as isize, reach.fract());
    let at = |i: isize| line[i.clamp(0, line.len() as isize - 1) as usize];
    let mut sum = [0.0; 3];
    (-whole..=whole).for_each(|i| (0..3).for_each(|c| sum[c] += at(i)[c]));
    let share = 1.0 / (2.0 * reach + 1.0);
    for i in 0..line.len() as isize {
        let (before, after) = (at(i - whole - 1), at(i + whole + 1));
        put(i as usize, std::array::from_fn(|c| (sum[c] + part * (before[c] + after[c])) * share));
        let gone = at(i - whole);
        (0..3).for_each(|c| sum[c] += after[c] - gone[c]);
    }
}

/// Where a pixel of the glass gets its light from, and what happens to it.
struct Ray {
    /// For red, green and blue: they part a little where the glass bends most.
    from: [(f32, f32); 3],
    /// How much darker it is at the rounded edge, and how much white shines on it.
    dark: f32,
    white: f32,
}

/// Glass of one shape and look, to see any picture through.
pub struct Glass {
    size: (usize, usize),
    /// How much of each pixel it covers, 0 to 255.
    pub cover: Vec<u8>,
    kind: Kind,
}

enum Kind {
    /// Only blurs, this much: the colour of the notch is drawn on top.
    Frosted(f32),
    Clear { rays: Vec<Ray>, blur: f32, dim: f32, tint: f32, color: Rgb },
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The distance to the edge of a box with round corners, from its top left one clockwise: negative inside.
fn boxed((x, y): (f32, f32), [left, top, w, h]: Area, round: [f32; 4]) -> f32 {
    let (ox, oy) = (x - left - w / 2.0, y - top - h / 2.0);
    let side = if oy < 0.0 { [round[0], round[1]] } else { [round[3], round[2]] };
    let radius = (w.min(h) / 2.0).min(if ox < 0.0 { side[0] } else { side[1] });
    let (qx, qy) = (ox.abs() - w / 2.0 + radius, oy.abs() - h / 2.0 + radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// The parts of the glass, in pixels: one, or two when it is bent around a corner of the screen.
struct Outline {
    parts: [(Area, [f32; 4]); 2],
    bent: bool,
    /// The inner corner between the two.
    inner: (f32, f32),
    scale: f32,
}

impl Outline {
    fn at(&self, p: (f32, f32)) -> f32 {
        let a = boxed(p, self.parts[0].0, self.parts[0].1);
        if !self.bent {
            return a;
        }
        let b = boxed(p, self.parts[1].0, self.parts[1].1);
        let away = (p.0 - self.inner.0).hypot(p.1 - self.inner.1) / self.scale;
        let melt = 26.0 * self.scale * (1.0 - smoothstep(12.0, 40.0, away)); // rounds the inner corner, and only that
        let h = (melt - (a - b).abs()).max(0.0) / melt.max(0.001);
        a.min(b) - h * h * melt * 0.25
    }
}

/// What the glass is part of.
#[derive(Clone, Copy)]
pub enum Body {
    /// A notch on this edge of the screen, or bent around this corner (see `rail::Strip::corner`).
    Notch(Shape, Position),
    Menu,
}

impl Glass {
    /// Frosted glass for something that covers so much of each pixel.
    pub fn frosted(size: (usize, usize), cover: Vec<u8>, scale: f64) -> Glass {
        Glass { size, cover, kind: Kind::Frosted(10.0 * scale as f32) }
    }

    /// Clear glass that fills `size` pixels.
    pub fn clear(size: (usize, usize), body: Body, cfg: &Config, scale: f64) -> Glass {
        let (scale, all) = (scale as f32, [0.0, 0.0, size.0 as f32, size.1 as f32]);
        let near = cfg.glass_corners.clamp(0, 24) as f32;
        // square, it goes on behind the edge of the screen: no rim there
        let more = if near > 0.0 { 0.0 } else { 40.0 };
        let part = |[x, y, w, h]: Area, [left, top, right, bottom]: [bool; 4]| {
            let (by, round) = (|edge| if edge { more } else { 0.0 }, |edge| if edge { near } else { 24.0 } * scale);
            let area = [x - by(left), y - by(top), w + by(left) + by(right), h + by(top) + by(bottom)];
            (area, [round(top || left), round(top || right), round(bottom || right), round(bottom || left)])
        };
        let outline = match body {
            Body::Notch(shape, corner) if shape.bent() => {
                let (right, bottom) = (is_right(corner), is_bottom(corner));
                let [thick, wide] = [shape.body.1, shape.leg.0].map(|v| v as f32 * scale);
                let arm = [0.0, if bottom { all[3] - thick } else { 0.0 }, all[2], thick];
                let leg = [if right { all[2] - wide } else { 0.0 }, 0.0, wide, all[3]];
                let inner = (if right { leg[0] } else { wide }, if bottom { arm[1] } else { thick });
                // each part ends at the desktop, but goes on behind both edges of the screen
                let arm = part(arm, [!right, !bottom, right, bottom]);
                Outline { parts: [arm, part(leg, [!right, !bottom, right, bottom])], bent: true, inner, scale }
            }
            _ => {
                let on = |edge| matches!(body, Body::Notch(_, on) if on == edge);
                let one = part(all, [on(Position::Left), on(Position::Top), on(Position::Right), on(Position::Bottom)]);
                Outline { parts: [one, one], bent: false, inner: (0.0, 0.0), scale }
            }
        };
        let thin = match body {
            Body::Notch(shape, _) if shape.bent() => shape.body.1.min(shape.leg.0) as f32,
            _ => all[2].min(all[3]) / scale,
        };
        let [bend, blur, shine, tint] = [cfg.glass_bend, cfg.glass_blur, cfg.glass_shine, cfg.glass_tint].map(|v| v.clamp(0, 100) as f32 / 100.0);
        let big = smoothstep(60.0, 110.0, thin); // drawer and menu carry text: thicker glass
        let rim = (thin * 0.42).min(22.0) * scale; // how far in from the edge it is round
        let (mut rays, mut cover) = (Vec::with_capacity(size.0 * size.1), Vec::with_capacity(size.0 * size.1));
        for at in (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x as f32 + 0.5, y as f32 + 0.5))) {
            let d = outline.at(at);
            cover.push(((0.5 - d).clamp(0.0, 1.0) * 255.0).round() as u8);
            let x = (-d / rim).clamp(0.0, 1.0);
            // flat in its middle, where nothing of this matters
            let (ox, oy) = if x < 1.0 {
                let across = outline.at((at.0 + 1.0, at.1)) - outline.at((at.0 - 1.0, at.1));
                let down = outline.at((at.0, at.1 + 1.0)) - outline.at((at.0, at.1 - 1.0));
                let len = across.hypot(down).max(0.001);
                (across / len, down / len)
            } else {
                (0.0, 0.0)
            };
            let far = (1.0 - (1.0 - (1.0 - x) * (1.0 - x)).sqrt()) * rim * 4.0 * bend;
            // light from the top left, that also leaves through the bottom right
            let light = (ox * 0.6 + oy * 0.8).powi(2);
            let line = 1.0 - smoothstep(0.6 * scale, 2.2 * scale, -d);
            let shines = [line * ((0.44 + 1.36 * light) * shine).min(1.0), (1.0 - x) * (1.0 - x) * 0.28 * shine * light, 0.03];
            rays.push(Ray {
                from: [0.9, 1.0, 1.1].map(|part| (at.0 - ox * far * part, at.1 - oy * far * part)),
                dark: 0.22 * (1.0 - x).powi(3),
                white: 1.0 - shines.iter().map(|s| 1.0 - s).product::<f32>(),
            });
        }
        let blur = mix(20.0 * blur * blur, 9.0 * (blur * 5.0).min(1.0) + 17.0 * (blur - 0.2).max(0.0), big) * scale;
        let color = [16, 8, 0].map(|at| (cfg.glass_color.0 >> at & 255) as f32 / 255.0);
        Glass { size, cover, kind: Kind::Clear { rays, blur: blur / 2.0, dim: mix(0.05, 1.3, big), tint: 0.75 * tint, color } }
    }

    /// Replaces the `picture` of what is behind by what one sees through the glass; beside it, that stays.
    pub fn look_through(&self, picture: &mut Pixels) {
        let (w, h) = self.size;
        assert_eq!((picture.len(), self.cover.len()), (w * h, w * h));
        let soft = blurred(picture, self.size, match self.kind { Kind::Frosted(blur) | Kind::Clear { blur, .. } => blur });
        for (i, (pixel, cover)) in picture.iter_mut().zip(&self.cover).enumerate().filter(|(_, (_, cover))| **cover > 0) {
            let c = match &self.kind {
                Kind::Frosted(_) => soft[i],
                Kind::Clear { rays, dim, tint, color, .. } => {
                    let ray = &rays[i];
                    let c: Rgb = std::array::from_fn(|c| between(&soft, self.size, ray.from[c], c) / 255.0);
                    let light = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
                    std::array::from_fn(|i| {
                        // the brighter, the more it is dimmed, so that white text shows
                        let c = mix(light, c[i], 1.15) / (1.0 + dim * light);
                        let c = mix(c, color[i], *tint) * (1.0 - ray.dark * light);
                        (c + (1.0 - c) * ray.white) * 255.0
                    })
                }
            };
            let part = *cover as f32 / 255.0;
            for (to, c) in pixel.iter_mut().zip([c[2], c[1], c[0]]) {
                *to = mix(*to as f32, c.clamp(0.0, 255.0), part).round() as u8;
            }
        }
    }
}

/// One colour between four pixels.
fn between(picture: &[Rgb], (w, h): (usize, usize), (x, y): (f32, f32), c: usize) -> f32 {
    let (x, y) = ((x - 0.5).clamp(0.0, (w - 1) as f32), (y - 0.5).clamp(0.0, (h - 1) as f32));
    let (left, top) = (x as usize, y as usize);
    let (right, low) = ((left + 1).min(w - 1), (top + 1).min(h - 1));
    let at = |x: usize, y: usize| picture[y * w + x][c];
    mix(mix(at(left, top), at(right, top), x.fract()), mix(at(left, low), at(right, low), x.fract()), y.fract())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Tint;

    fn plain(color: [u8; 4], n: usize) -> Vec<[u8; 4]> {
        vec![color; n]
    }

    #[test]
    fn blur_keeps_a_plain_colour_and_spreads_a_dot() {
        let size = (31, 21);
        assert!(blurred(&plain([10, 20, 30, 0], 31 * 21), size, 5.0).iter().flatten().zip([30.0, 20.0, 10.0].iter().cycle()).all(|(a, b)| (a - b).abs() < 0.01));
        let mut dot = plain([0; 4], 31 * 21);
        dot[10 * 31 + 15] = [255, 0, 0, 0];
        let soft = blurred(&dot, size, 2.0);
        let at = |x: usize, y: usize| soft[y * 31 + x][2];
        assert!((soft.iter().map(|c| c[2]).sum::<f32>() - 255.0).abs() < 0.5, "nothing gets lost");
        assert!((at(13, 10) - at(17, 10)).abs() < 0.01 && (at(15, 8) - at(13, 10)).abs() < 0.01, "the same in all directions");
        let spread: f32 = (0..31).map(|x| (x as f32 - 15.0).powi(2) * (0..21).map(|y| at(x, y)).sum::<f32>()).sum::<f32>() / 255.0;
        assert!((spread.sqrt() - 2.0).abs() < 0.25, "{spread}");
        assert_eq!(blurred(&dot, size, 0.0)[10 * 31 + 15], [0.0, 0.0, 255.0]);
    }

    #[test]
    fn it_covers_the_notch_and_nothing_else() {
        let straight = Shape::straight((100.0, 36.0));
        let covered = |glass: &Glass, x: usize, y: usize| glass.cover[y * glass.size.0 + x];
        let top = Glass::clear((100, 36), Body::Notch(straight, Position::Top), &Config::default(), 1.0);
        assert_eq!([(0, 0), (99, 0), (0, 35), (99, 35), (50, 18), (50, 35)].map(|(x, y)| covered(&top, x, y)), [255, 255, 0, 0, 255, 255]);
        let round = Config { glass_corners: 24, ..Config::default() };
        assert_eq!(covered(&Glass::clear((100, 36), Body::Notch(straight, Position::Top), &round, 1.0), 0, 0), 0);
        assert_eq!(covered(&Glass::clear((248, 300), Body::Menu, &Config::default(), 1.0), 0, 0), 0);
        let shape = Shape { body: (150.0, 36.0), leg: (51.0, 100.0) };
        for (corner, inside, beside) in [
            (Position::Top, (1, 1), (149, 99)),
            (Position::Right, (298, 2), (1, 198)),
            (Position::Bottom, (298, 198), (1, 1)),
            (Position::Left, (1, 198), (298, 1)),
        ] {
            let (corner, scale) = (corner, if corner == Position::Top { 1.0 } else { 2.0 });
            let size = if scale == 1.0 { (150, 100) } else { (300, 200) };
            // which corner each position stands for is `rail`'s business: look where the L has its hole
            let glass = Glass::clear(size, Body::Notch(shape, corner), &Config::default(), scale);
            let (right, bottom) = (is_right(corner), is_bottom(corner));
            let at = |x: bool, y: bool| covered(&glass, if x { size.0 - 2 } else { 1 }, if y { size.1 - 2 } else { 1 });
            assert_eq!((at(right, bottom), at(!right, !bottom)), (255, 0), "{corner:?} {inside:?} {beside:?}");
        }
    }

    #[test]
    fn beside_the_glass_all_stays_and_a_full_tint_shows() {
        let cfg = Config { glass_tint: 100, glass_shine: 0, glass_color: Tint(0xff0000), ..Config::default() };
        let glass = Glass::clear((100, 60), Body::Menu, &cfg, 1.0);
        let mut picture = plain([200, 200, 200, 0], 6000);
        glass.look_through(&mut picture);
        assert_eq!(picture[0], [200, 200, 200, 0]);
        let [blue, _, red, _] = picture[30 * 100 + 50];
        assert!(red > 220 && blue < 60, "{red} {blue}");
    }

    #[test]
    fn frosted_glass_only_blurs() {
        let cover = (0..100 * 40).map(|i| if i % 100 < 50 { 255 } else { 0 }).collect();
        let glass = Glass::frosted((100, 40), cover, 1.0);
        let stripes: Vec<[u8; 4]> = (0..100 * 40).map(|i| [if i % 100 / 5 % 2 == 0 { 200 } else { 0 }; 4]).collect();
        let mut picture = stripes.clone();
        glass.look_through(&mut picture);
        assert!((95..=105).contains(&picture[20 * 100 + 25][0]), "{}", picture[20 * 100 + 25][0]);
        assert_eq!(picture[20 * 100 + 60..][..30], stripes[20 * 100 + 60..][..30]);
    }

    #[test]
    fn it_bends_at_its_rim_only() {
        let glass = |bend| Glass::clear((120, 60), Body::Menu, &Config { glass_bend: bend, glass_blur: 0, glass_shine: 0, ..Config::default() }, 1.0);
        let stripes: Vec<[u8; 4]> = (0..60 * 120).map(|i| [if i % 120 / 6 % 2 == 0 { 230 } else { 20 }; 4]).collect();
        let see = |bend| {
            let mut picture = stripes.clone();
            glass(bend).look_through(&mut picture);
            picture
        };
        let (flat, bent) = (see(0), see(100));
        let differ = |from: usize, to: usize| (from..to).any(|x| flat[30 * 120 + x][1].abs_diff(bent[30 * 120 + x][1]) > 40);
        assert!(differ(1, 20) && !differ(45, 75));
    }

    /// To compare it with KWin's: LENS="in out width height scale x-body..." on raw pixels.
    #[test]
    #[ignore]
    fn show() {
        let args = std::env::var("LENS").unwrap();
        let args: Vec<_> = args.split(' ').collect();
        let [w, h, scale, bend, blur, corners] = std::array::from_fn(|i| args[i + 2].parse::<i32>().unwrap());
        let cfg = Config { glass_bend: bend, glass_blur: blur, glass_corners: corners, ..Config::default() };
        let raw = std::fs::read(args[0]).unwrap();
        let mut picture = raw.as_chunks::<4>().0.to_vec();
        let shape = Shape::straight((w as f64 / scale as f64, h as f64 / scale as f64));
        let begin = std::time::Instant::now();
        let glass = Glass::clear((w as usize, h as usize), Body::Notch(shape, Position::Top), &cfg, scale as f64);
        let made = begin.elapsed();
        glass.look_through(&mut picture);
        println!("made in {made:?}, looked through in {:?}", begin.elapsed() - made);
        std::fs::write(args[1], picture.as_flattened()).unwrap();
    }
}
