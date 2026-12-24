//! Finished pictures of the icons. Drawing one costs far more than showing it again, and all they do repeats.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use cairo::{Context, Format, ImageSurface};

use crate::mascot::{self, BEAT, BLEED, Scene};
use crate::pet;
use crate::state::Agent;

/// What an icon does while it works or asks repeats after this (s), in so many pictures: 30 a second.
const LOOP: f64 = 2.0 * BEAT;
const PICTURES: usize = 84;
/// After so many steps without being shown, an icon's pictures go when there are others to keep.
const FORGET: usize = 90;

/// The icon, whether it asks (or works), its size and the scale of the screen.
type Key = (Agent, bool, (i32, i32), u64);

struct Reel {
    pictures: Vec<Option<ImageSurface>>,
    shown: usize,
}

thread_local! {
    static STEP: Cell<usize> = const { Cell::new(0) };
    static REELS: RefCell<HashMap<Key, Reel>> = RefCell::default();
}

/// On to the next picture. Counted, not read from a clock: a timer that is a little early or late would show one picture
/// twice and leave out another.
pub fn step() {
    STEP.set(STEP.get() + 1);
}

/// Nothing moves any more: frees the pictures.
pub fn clear() {
    REELS.with_borrow_mut(HashMap::clear);
}

/// `agent`'s icon as it is now, w×h and `BLEED` around that. Not to be drawn on: it is shown again.
pub fn picture(agent: Agent, scene: Scene, size: (i32, i32), scale: f64) -> Option<ImageSurface> {
    let step = STEP.get();
    let asks = match scene {
        // a pet has a rhythm of its own, and is a picture already
        Scene::Work | Scene::Alert if pet::get(agent).is_none() => scene == Scene::Alert,
        _ => return draw(agent, scene, size, scale, step),
    };
    let (key, at) = ((agent, asks, size, scale.to_bits()), step % PICTURES);
    REELS.with_borrow_mut(|reels| {
        if !reels.contains_key(&key) {
            reels.retain(|_, reel| step - reel.shown < FORGET);
        }
        let reel = reels.entry(key).or_insert_with(|| Reel { pictures: vec![None; PICTURES], shown: step });
        reel.shown = step;
        if reel.pictures[at].is_none() {
            reel.pictures[at] = draw(agent, scene, size, scale, at);
        }
        reel.pictures[at].clone()
    })
}

fn draw(agent: Agent, scene: Scene, (w, h): (i32, i32), scale: f64, step: usize) -> Option<ImageSurface> {
    let px = |len: i32| ((len + 2 * BLEED) as f64 * scale).ceil() as i32;
    let picture = ImageSurface::create(Format::ARgb32, px(w), px(h)).ok()?;
    picture.set_device_scale(scale, scale);
    let cr = Context::new(&picture).ok()?;
    cr.translate(BLEED as f64, BLEED as f64);
    mascot::draw(&cr, w as f64, h as f64, agent, scene, step as f64 * LOOP / PICTURES as f64);
    Some(picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENTS: [Agent; 5] = [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Antigravity, Agent::Custom];

    fn pixels(picture: ImageSurface) -> Vec<u8> {
        let (w, h) = (picture.width(), picture.height());
        let mut copy = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let cr = Context::new(&copy).unwrap();
        picture.set_device_scale(1.0, 1.0);
        cr.set_source_surface(&picture, 0.0, 0.0).unwrap();
        cr.paint().unwrap();
        drop(cr);
        copy.data().unwrap().to_vec()
    }

    #[test]
    fn a_loop_ends_where_it_begins() {
        for agent in AGENTS {
            for scene in [Scene::Work, Scene::Alert] {
                for at in [0, 1, 20, 41, 83] {
                    let [a, b] = [at, at + PICTURES].map(|n| pixels(draw(agent, scene, (45, 30), 1.0, n).unwrap()));
                    let most = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(most <= Some(2), "{agent:?} {scene:?} picture {at} differs by {most:?} a loop later");
                }
            }
        }
    }

    #[test]
    fn each_picture_is_drawn_once_and_kept_only_while_shown() {
        let kept = || REELS.with_borrow(|r| (r.len(), r.values().flat_map(|r| &r.pictures).flatten().count()));
        let show = |agent, scene| picture(agent, scene, (30, 30), 1.5).unwrap();
        clear();
        let first = show(Agent::Cursor, Scene::Work);
        assert_eq!((first.width(), first.height()), (54, 54));
        assert_eq!(first.to_raw_none(), show(Agent::Cursor, Scene::Work).to_raw_none());
        for _ in 0..PICTURES {
            step();
            show(Agent::Cursor, Scene::Work);
        }
        assert_eq!(kept(), (1, PICTURES));
        assert_eq!(first.to_raw_none(), show(Agent::Cursor, Scene::Work).to_raw_none(), "the same one, a loop later");
        show(Agent::Cursor, Scene::Sleep);
        show(Agent::Cursor, Scene::Done(0.5));
        assert_eq!(kept(), (1, PICTURES), "what does not repeat is not kept");
        (0..FORGET).for_each(|_| step());
        show(Agent::Cursor, Scene::Alert);
        assert_eq!(kept(), (1, 1), "it works no longer, it asks");
        clear();
        assert_eq!(kept(), (0, 0));
    }
}
