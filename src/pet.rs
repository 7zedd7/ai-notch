//! Animated sprite-sheet mascots in the ChatGPT "pets" layout: 8 columns of cells with a
//! 192:208 aspect ratio, one animation per row (we use 0 idle, 6 waiting, 7 running). Any agent can
//! be given one with `~/.config/ai-notch/pets/<agent>.png|webp`, and a pet sheet under `~/.codex/pets` is used for
//! ChatGPT / Codex automatically. Frames are cropped and downscaled once at load, so a sheet costs
//! a few hundred KB, not the 14 MB of a full-size atlas.
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

use cairo::{Context, ImageSurface};

use crate::mascot::Scene;
use crate::state::Agent;

/// Frames are stored at this height (px), enough for a 24 px icon at 2× scale.
pub const STORE_H: i32 = 56;

/// Rows we use and their frame durations (ms), from the pet layout spec.
pub const IDLE: usize = 0;
pub const WAITING: usize = 6;
pub const RUNNING: usize = 7;
pub const DURATIONS: [(usize, &[u32]); 3] = [
    (IDLE, &[280, 110, 110, 140, 140, 320]),
    (WAITING, &[150, 150, 150, 150, 150, 260]),
    (RUNNING, &[120, 120, 120, 120, 120, 220]),
];

pub struct Pet {
    pub rows: HashMap<usize, Vec<ImageSurface>>,
}

impl Pet {
    /// Draws the frame for `scene` at `t` seconds, fitted and centred in w×h.
    pub fn draw(&self, cr: &Context, w: f64, h: f64, scene: Scene, t: f64) {
        // idle holds its first frame: the notch never ticks while every agent is idle
        let row = match scene {
            Scene::Work => RUNNING,
            Scene::Alert => WAITING,
            Scene::Sleep | Scene::Done(_) | Scene::Error(_) => IDLE,
        };
        let Some(frames) = self.rows.get(&row).or_else(|| self.rows.get(&IDLE)) else { return };
        let moving = matches!(scene, Scene::Work | Scene::Alert);
        let i = if moving { frame_at(row, frames.len(), t) } else { 0 };
        let f = &frames[i];
        let (fw, fh) = (f.width() as f64, f.height() as f64);
        // leave room for the bounce so the top never clips
        let s = (w / fw).min(h * 0.9 / fh);
        // busy pets bounce; idle ones are dimmed (by `mascot::draw`), so the two can't be confused at a glance
        let bounce = if scene == Scene::Work { -(t * PI / 0.45).sin().abs() * h * 0.1 } else { 0.0 };
        cr.save().ok();
        cr.translate((w - fw * s) / 2.0, h - fh * s + bounce);
        cr.scale(s, s);
        let _ = cr.set_source_surface(f, 0.0, 0.0);
        let _ = cr.paint();
        cr.restore().ok();
    }
}

/// Which frame of `row` (with `n` frames present) is showing at `t` seconds.
fn frame_at(row: usize, n: usize, t: f64) -> usize {
    let durations = DURATIONS.iter().find(|(r, _)| *r == row).map_or(&[][..], |(_, d)| *d);
    let d: Vec<u32> = (0..n).map(|i| durations.get(i).copied().unwrap_or(150)).collect();
    let total: u32 = d.iter().sum();
    let mut at = ((t * 1000.0) as u64 % total.max(1) as u64) as u32;
    for (i, ms) in d.iter().enumerate() {
        if at < *ms {
            return i;
        }
        at -= ms;
    }
    0
}

thread_local! {
    static PETS: RefCell<HashMap<Agent, Option<Rc<Pet>>>> = RefCell::default();
}

/// The agent's pet, loaded once on first use; None means "draw the vector mascot".
pub fn get(agent: Agent) -> Option<Rc<Pet>> {
    PETS.with(|m| m.borrow_mut().entry(agent).or_insert_with(|| crate::pet_file::load(agent).map(Rc::new)).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_timing_follows_durations() {
        assert_eq!(frame_at(RUNNING, 6, 0.0), 0);
        assert_eq!(frame_at(RUNNING, 6, 0.125), 1);
        assert_eq!(frame_at(RUNNING, 6, 0.82), 0); // 820 ms = one full loop
        assert_eq!(frame_at(RUNNING, 6, 0.81), 5);
    }
}
