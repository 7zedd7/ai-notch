//! Animated sprite-sheet mascots in the ChatGPT "pets" layout: 8 columns of cells with a
//! 192:208 aspect ratio, one animation per row (we use 0 idle, 6 waiting, 7 running). Claude's sheet is bundled; any agent can be overridden with
//! `~/.config/ai-notch/pets/<agent>.png|webp`, and a pet sheet under `~/.codex/pets` is used for
//! ChatGPT / Codex automatically. Frames are cropped and downscaled once at load, so a sheet costs
//! a few hundred KB, not the 14 MB of a full-size atlas.
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::cairo::{Context, Format, ImageSurface};
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::{gio, glib};

use crate::mascot::Scene;
use crate::state::Agent;

const CLAUDE_SHEET: &[u8] = include_bytes!("../assets/pets/claude.png");
/// Frames are stored at this height (px), enough for a 24 px icon at 2× scale.
const STORE_H: i32 = 56;

/// Rows we use and their frame durations (ms), from the pet layout spec.
const IDLE: usize = 0;
const WAITING: usize = 6;
const RUNNING: usize = 7;
const DURATIONS: [(usize, &[u32]); 3] = [
    (IDLE, &[280, 110, 110, 140, 140, 320]),
    (WAITING, &[150, 150, 150, 150, 150, 260]),
    (RUNNING, &[120, 120, 120, 120, 120, 220]),
];

pub struct Pet {
    rows: HashMap<usize, Vec<ImageSurface>>,
}

impl Pet {
    fn from_pixbuf(sheet: &Pixbuf) -> Option<Pet> {
        let cell_w = sheet.width() / 8;
        let cell_h = cell_w * 208 / 192;
        if cell_w == 0 || sheet.height() < cell_h * (RUNNING as i32 + 1) || !sheet.has_alpha() {
            return None;
        }
        // one bounding box over every frame we use, so the character keeps one scale and position
        let cells: Vec<(usize, usize)> = DURATIONS
            .iter()
            .flat_map(|(row, d)| (0..d.len()).map(move |c| (*row, c)))
            .collect();
        let mut bbox: Option<(i32, i32, i32, i32)> = None;
        for &(row, col) in &cells {
            let sub = sheet.new_subpixbuf(col as i32 * cell_w, row as i32 * cell_h, cell_w, cell_h);
            if let Some((x0, y0, x1, y1)) = opaque_bounds(&sub) {
                bbox = Some(match bbox {
                    None => (x0, y0, x1, y1),
                    Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
                });
            }
        }
        let (bx0, by0, bx1, by1) = bbox?;
        let (bw, bh) = (bx1 - bx0 + 1, by1 - by0 + 1);
        let scale = STORE_H as f64 / bh as f64;
        let (sw, sh) = (((bw as f64 * scale).round() as i32).max(1), STORE_H);
        let mut rows = HashMap::new();
        for (row, durations) in DURATIONS {
            let frames: Vec<_> = (0..durations.len())
                .filter_map(|col| {
                    let sub = sheet.new_subpixbuf(col as i32 * cell_w + bx0, row as i32 * cell_h + by0, bw, bh);
                    opaque_bounds(&sub)?; // an empty cell: the sheet doesn't have this frame
                    to_surface(&sub.scale_simple(sw, sh, InterpType::Hyper)?)
                })
                .collect();
            if !frames.is_empty() {
                rows.insert(row, frames);
            }
        }
        rows.contains_key(&IDLE).then_some(Pet { rows })
    }

    /// Draws the frame for `scene` at `t` seconds, fitted and centred in w×h.
    pub fn draw(&self, cr: &Context, w: f64, h: f64, scene: Scene, t: f64) {
        // idle holds its first frame: the notch never ticks while every agent is idle
        let row = match scene {
            Scene::Work => RUNNING,
            Scene::Alert => WAITING,
            Scene::Sleep => IDLE,
        };
        let Some(frames) = self.rows.get(&row).or_else(|| self.rows.get(&IDLE)) else { return };
        let i = if scene == Scene::Sleep { 0 } else { frame_at(row, frames.len(), t) };
        let f = &frames[i];
        let (fw, fh) = (f.width() as f64, f.height() as f64);
        // leave room for the bounce so the top never clips
        let s = (w / fw).min(h * 0.9 / fh);
        // busy pets bounce; idle ones are dimmed, so the two can't be confused at a glance
        let bounce = if scene == Scene::Sleep { 0.0 } else { -(t * PI / 0.45).sin().abs() * h * 0.1 };
        cr.save().ok();
        cr.translate((w - fw * s) / 2.0, h - fh * s + bounce);
        cr.scale(s, s);
        let _ = cr.set_source_surface(f, 0.0, 0.0);
        let _ = cr.paint_with_alpha(if scene == Scene::Sleep { 0.5 } else { 1.0 });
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

/// Bounding box (inclusive) of pixels with alpha > 24, or None for an empty cell.
fn opaque_bounds(p: &Pixbuf) -> Option<(i32, i32, i32, i32)> {
    let (w, h, stride, n) = (p.width(), p.height(), p.rowstride() as usize, p.n_channels() as usize);
    let px = p.read_pixel_bytes();
    let mut b: Option<(i32, i32, i32, i32)> = None;
    for y in 0..h {
        for x in 0..w {
            if px[y as usize * stride + x as usize * n + 3] > 24 {
                b = Some(match b {
                    None => (x, y, x, y),
                    Some((a, bb, c, d)) => (a.min(x), bb.min(y), c.max(x), d.max(y)),
                });
            }
        }
    }
    b
}

/// RGBA pixbuf -> premultiplied ARGB32 cairo surface.
fn to_surface(p: &Pixbuf) -> Option<ImageSurface> {
    let (w, h, stride, n) = (p.width(), p.height(), p.rowstride() as usize, p.n_channels() as usize);
    let src = p.read_pixel_bytes();
    let mut surf = ImageSurface::create(Format::ARgb32, w, h).ok()?;
    let dst_stride = surf.stride() as usize;
    {
        let mut dst = surf.data().ok()?;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let s = &src[y * stride + x * n..];
                let a = s[3] as u32;
                let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
                let o = y * dst_stride + x * 4;
                dst[o..o + 4].copy_from_slice(&[pm(s[2]), pm(s[1]), pm(s[0]), a as u8]); // BGRA (LE ARGB32)
            }
        }
    }
    Some(surf)
}

fn config_pets_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|c| c.join("ai-notch").join("pets"))
}

fn slug(a: Agent) -> &'static str {
    match a {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Cursor => "cursor",
        Agent::Antigravity => "antigravity",
        Agent::Custom => "custom",
    }
}

fn load_file(path: &Path) -> Option<Pet> {
    match Pixbuf::from_file(path) {
        Ok(p) => Pet::from_pixbuf(&p).or_else(|| {
            eprintln!("ai-notch: {} is not a pet sprite sheet (8 columns, 192:208 cells)", path.display());
            None
        }),
        Err(e) => {
            let hint = if path.extension().is_some_and(|e| e == "webp") { " (WebP needs webp-pixbuf-loader)" } else { "" };
            eprintln!("ai-notch: cannot load {}: {e}{hint}", path.display());
            None
        }
    }
}

/// First sprite sheet found under `~/.codex/pets` (the ChatGPT app's downloaded pets).
fn codex_pet() -> Option<Pet> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")))?;
    let mut stack = vec![home.join("pets")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "png" || e == "webp")
                && let Some(pet) = load_file(&p) {
                    return Some(pet);
                }
        }
    }
    None
}

fn load(agent: Agent) -> Option<Pet> {
    if let Some(dir) = config_pets_dir() {
        for ext in ["png", "webp"] {
            let p = dir.join(format!("{}.{ext}", slug(agent)));
            if p.is_file()
                && let Some(pet) = load_file(&p) {
                    return Some(pet);
                }
        }
    }
    match agent {
        Agent::Claude => {
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(CLAUDE_SHEET));
            Pet::from_pixbuf(&Pixbuf::from_stream(&stream, gio::Cancellable::NONE).ok()?)
        }
        Agent::Codex => codex_pet(),
        _ => None,
    }
}

thread_local! {
    static PETS: RefCell<HashMap<Agent, Option<Rc<Pet>>>> = RefCell::default();
}

/// The agent's pet, loaded once on first use; None means "draw the vector mascot".
pub fn get(agent: Agent) -> Option<Rc<Pet>> {
    PETS.with(|m| m.borrow_mut().entry(agent).or_insert_with(|| load(agent).map(Rc::new)).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_claude_sheet_loads_every_scene() {
        let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(CLAUDE_SHEET));
        let pet = Pet::from_pixbuf(&Pixbuf::from_stream(&stream, gio::Cancellable::NONE).unwrap()).unwrap();
        for row in [IDLE, WAITING, RUNNING] {
            assert!(pet.rows.get(&row).is_some_and(|f| !f.is_empty()), "row {row}");
            assert!(pet.rows[&row].iter().all(|f| f.height() == STORE_H));
        }
        let surf = ImageSurface::create(Format::ARgb32, 24, 24).unwrap();
        let cr = Context::new(&surf).unwrap();
        for s in [Scene::Sleep, Scene::Work, Scene::Alert] {
            pet.draw(&cr, 24.0, 24.0, s, 1.234);
        }
    }

    #[test]
    fn frame_timing_follows_durations() {
        assert_eq!(frame_at(RUNNING, 6, 0.0), 0);
        assert_eq!(frame_at(RUNNING, 6, 0.125), 1);
        assert_eq!(frame_at(RUNNING, 6, 0.82), 0); // 820 ms = one full loop
        assert_eq!(frame_at(RUNNING, 6, 0.81), 5);
    }
}
