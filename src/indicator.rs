//! Cairo drawing for the notch: per-operation status animations and agent brand marks.
//! Pure functions of (what, time): no timers or state here.
use std::f64::consts::{PI, TAU};

use gtk::cairo::{Context, LineCap, LineJoin, LinearGradient};

use crate::state::{Agent, Op};

type Rgb = (f64, f64, f64);

const AMBER: Rgb = (0.961, 0.647, 0.141);
const RED: Rgb = (0.941, 0.322, 0.322);
const GREEN: Rgb = (0.243, 0.812, 0.557);
const GREY: Rgb = (0.42, 0.42, 0.459);
// Per-category accents, after CodeIsland's tool palette.
const EDIT_BLUE: Rgb = (0.50, 0.70, 1.00);
const READ_YELLOW: Rgb = (0.90, 0.80, 0.40);
const SEARCH_PURPLE: Rgb = (0.80, 0.60, 1.00);
const WEB_PINK: Rgb = (0.93, 0.56, 0.90);
const DELEGATE_ORANGE: Rgb = (1.00, 0.60, 0.40);

pub fn agent_color(a: Agent) -> Rgb {
    match a {
        Agent::Claude => (0.851, 0.467, 0.341),      // terracotta #D97757
        Agent::Codex => (0.063, 0.725, 0.506),       // emerald #10B981
        Agent::Cursor => (0.86, 0.86, 0.89),         // Cursor's light facet
        Agent::Antigravity => (0.133, 0.827, 0.933), // cyan #22D3EE
        Agent::Custom => (0.655, 0.545, 0.980),      // violet #A78BFA
    }
}

fn src(cr: &Context, (r, g, b): Rgb, a: f64) {
    cr.set_source_rgba(r, g, b, a);
}

fn circle(cr: &Context, c: Rgb, a: f64, cx: f64, cy: f64, rad: f64) {
    src(cr, c, a);
    cr.arc(cx, cy, rad, 0.0, TAU);
    let _ = cr.fill();
}

fn round_stroke(cr: &Context, width: f64) {
    cr.set_line_width(width);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
}

/// Status animation. `t`: monotonic seconds (phase). `in_state`: seconds since the state was entered.
pub fn draw_op(cr: &Context, w: f64, h: f64, op: Op, agent: Agent, t: f64, in_state: f64) {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let ac = agent_color(agent);
    match op {
        Op::Idle => circle(cr, GREY, 0.8, cx, cy, 2.5),
        Op::Thinking => {
            // three dots in a travelling wave
            for i in 0..3 {
                let lift = (t * TAU * 1.4 - i as f64 * 0.9).sin().max(0.0);
                circle(cr, ac, 0.45 + 0.55 * lift, cx + (i as f64 - 1.0) * 5.5, cy + 1.5 - 3.0 * lift, 1.8);
            }
        }
        Op::Command => {
            // terminal prompt: nudging chevron + blinking block caret
            let nudge = 0.8 * (t * TAU * 1.2).sin().max(0.0);
            src(cr, ac, 1.0);
            round_stroke(cr, 1.7);
            cr.move_to(3.5 + nudge, cy - 3.5);
            cr.line_to(7.5 + nudge, cy);
            cr.line_to(3.5 + nudge, cy + 3.5);
            let _ = cr.stroke();
            if (t * 2.0).fract() < 0.6 {
                src(cr, ac, 0.9);
                cr.rectangle(10.5, cy + 1.5, 7.0, 2.2);
                let _ = cr.fill();
            }
        }
        Op::Change => {
            // pen writing a wave left to right, with a bright nib
            let k = (t / 1.4).fract();
            let x_end = 2.0 + 18.0 * k;
            src(cr, EDIT_BLUE, 0.85);
            round_stroke(cr, 1.6);
            let mut x = 2.0;
            cr.move_to(x, cy + 2.5 * (x * 0.9).sin());
            while x < x_end {
                x = (x + 0.75).min(x_end);
                cr.line_to(x, cy + 2.5 * (x * 0.9).sin());
            }
            let _ = cr.stroke();
            circle(cr, (1.0, 1.0, 1.0), 0.9, x_end, cy + 2.5 * (x_end * 0.9).sin(), 1.4);
        }
        Op::Read => {
            // page with text lines and a scanning highlight
            src(cr, READ_YELLOW, 0.9);
            cr.set_line_width(1.2);
            cr.rectangle(6.5, 1.5, 9.0, h - 3.0);
            let _ = cr.stroke();
            let scan = 3.5 + (h - 7.0) * (0.5 - 0.5 * (t * TAU / 1.6).cos());
            for i in 0..4 {
                let y = 4.0 + i as f64 * 2.6;
                let near = 1.0 - ((y - scan).abs() / 3.0).min(1.0);
                src(cr, READ_YELLOW, 0.35 + 0.65 * near);
                cr.rectangle(8.5, y, if i == 3 { 3.5 } else { 5.0 }, 1.1);
                let _ = cr.fill();
            }
        }
        Op::Search => {
            // magnifier circling over the content
            let (mx, my) = (cx - 1.0 + 3.0 * (t * TAU * 0.8).cos(), cy - 1.0 + 1.8 * (t * TAU * 0.8).sin());
            src(cr, SEARCH_PURPLE, 1.0);
            round_stroke(cr, 1.6);
            cr.arc(mx, my, 3.6, 0.0, TAU);
            let _ = cr.stroke();
            cr.move_to(mx + 2.6, my + 2.6);
            cr.line_to(mx + 5.2, my + 5.2);
            let _ = cr.stroke();
        }
        Op::Web => {
            // globe with a rotating meridian
            let r = 6.2;
            src(cr, WEB_PINK, 0.95);
            cr.set_line_width(1.3);
            cr.arc(cx, cy, r, 0.0, TAU);
            let _ = cr.stroke();
            cr.move_to(cx - r, cy);
            cr.line_to(cx + r, cy);
            let _ = cr.stroke();
            let mw = (r * (t * TAU * 0.5).cos()).abs().max(0.3);
            cr.save().ok();
            cr.translate(cx, cy);
            cr.scale(mw / r, 1.0);
            cr.arc(0.0, 0.0, r, 0.0, TAU);
            cr.restore().ok();
            let _ = cr.stroke();
        }
        Op::Delegate => {
            // two agents orbiting each other
            for i in 0..2 {
                let a = t * TAU * 0.9 + i as f64 * PI;
                circle(cr, DELEGATE_ORANGE, 0.95, cx + 5.0 * a.cos(), cy + 3.0 * a.sin(), 2.2);
            }
            circle(cr, DELEGATE_ORANGE, 0.35, cx, cy, 1.4);
        }
        Op::Tool => {
            // generic 3-bar waveform
            let (bw, gap) = (3.0, 2.5);
            let x0 = cx - (3.0 * bw + 2.0 * gap) / 2.0 + bw / 2.0;
            src(cr, ac, 1.0);
            round_stroke(cr, bw);
            for i in 0..3 {
                let amp = 0.3 + 0.7 * (0.5 + 0.5 * (t * TAU * 1.3 + i as f64 * 1.9).sin());
                let half = ((h - 4.0) * amp - bw).max(0.0) / 2.0;
                let x = x0 + i as f64 * (bw + gap);
                cr.move_to(x, cy - half);
                cr.line_to(x, cy + half);
            }
            let _ = cr.stroke();
        }
        Op::Approval => {
            // expanding ring every 1.2s around a solid amber dot
            let f = (t % 1.2) / 1.2;
            src(cr, AMBER, 0.7 * (1.0 - f));
            cr.set_line_width(1.5);
            cr.arc(cx, cy, 4.0 + 4.0 * f, 0.0, TAU);
            let _ = cr.stroke();
            circle(cr, AMBER, 1.0, cx, cy, 4.0);
        }
        Op::Error => {
            let p = 0.5 - 0.5 * (t * TAU / 2.0).cos();
            circle(cr, RED, 0.20 * p, cx, cy, 7.0);
            circle(cr, RED, 0.75 + 0.25 * p, cx, cy, 5.0);
            src(cr, (0.07, 0.07, 0.09), 1.0);
            round_stroke(cr, 1.5);
            cr.move_to(cx, cy - 2.6);
            cr.line_to(cx, cy + 0.4);
            let _ = cr.stroke();
            circle(cr, (0.07, 0.07, 0.09), 1.0, cx, cy + 2.4, 0.85);
        }
        Op::Done => {
            let k = (in_state / 0.7).min(1.0);
            if k < 1.0 {
                src(cr, GREEN, 0.5 * (1.0 - k));
                cr.set_line_width(1.5);
                cr.arc(cx, cy, 4.0 + 5.0 * k, 0.0, TAU);
                let _ = cr.stroke();
            }
            let s = 0.6 + 0.4 * (1.0 - (1.0 - k).powi(3));
            src(cr, GREEN, (in_state / 0.2).min(1.0));
            round_stroke(cr, 2.0);
            cr.move_to(cx - 4.0 * s, cy);
            cr.line_to(cx - 1.2 * s, cy + 3.0 * s);
            cr.line_to(cx + 4.5 * s, cy - 3.5 * s);
            let _ = cr.stroke();
        }
    }
}

/// Minimal vector brand marks, drawn centered in a `size`-px square.
pub fn draw_icon(cr: &Context, w: f64, h: f64, agent: Agent) {
    let s = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    match agent {
        Agent::Claude => {
            // terracotta starburst: 10 rays, alternating lengths
            src(cr, agent_color(agent), 1.0);
            round_stroke(cr, s * 0.12);
            for i in 0..10 {
                let a = i as f64 * TAU / 10.0 - PI / 2.0;
                let r1 = s * if i % 2 == 0 { 0.46 } else { 0.36 };
                cr.move_to(cx + s * 0.07 * a.cos(), cy + s * 0.07 * a.sin());
                cr.line_to(cx + r1 * a.cos(), cy + r1 * a.sin());
            }
            let _ = cr.stroke();
        }
        Agent::Codex => {
            // six-petal knot from three interlaced loops
            src(cr, agent_color(agent), 1.0);
            cr.set_line_width(s * 0.09);
            for i in 0..3 {
                cr.save().ok();
                cr.translate(cx, cy);
                cr.rotate(i as f64 * PI / 3.0);
                cr.scale(1.0, 0.42);
                cr.arc(0.0, 0.0, s * 0.42, 0.0, TAU);
                cr.restore().ok();
                let _ = cr.stroke();
            }
        }
        Agent::Cursor => {
            // faceted hexagon gem with a diagonal highlight
            let (rx, ry) = (s * 0.42, s * 0.47);
            let p = [
                (cx, cy - ry),
                (cx + rx, cy - ry * 0.5),
                (cx + rx, cy + ry * 0.5),
                (cx, cy + ry),
                (cx - rx, cy + ry * 0.5),
                (cx - rx, cy - ry * 0.5),
            ];
            src(cr, (0.55, 0.55, 0.58), 1.0);
            cr.move_to(p[0].0, p[0].1);
            for q in &p[1..] {
                cr.line_to(q.0, q.1);
            }
            cr.close_path();
            let _ = cr.fill();
            src(cr, (0.90, 0.90, 0.92), 1.0);
            cr.move_to(p[0].0, p[0].1);
            cr.line_to(p[1].0, p[1].1);
            cr.line_to(p[2].0, p[2].1);
            cr.line_to(cx, cy);
            cr.close_path();
            let _ = cr.fill();
            src(cr, (1.0, 1.0, 1.0), 1.0);
            round_stroke(cr, s * 0.08);
            cr.move_to(p[5].0 + s * 0.06, p[5].1 + s * 0.04);
            cr.line_to(cx, cy);
            cr.line_to(p[3].0, p[3].1 - s * 0.06);
            let _ = cr.stroke();
        }
        Agent::Antigravity => {
            // smooth pointed arch (rising off the baseline) with a four-colour sweep
            let (l, r) = (cx - s * 0.40, cx + s * 0.40);
            let (base, apex) = (cy + s * 0.38, cy - s * 0.40);
            let g = LinearGradient::new(l, 0.0, r, 0.0);
            g.add_color_stop_rgb(0.00, 0.26, 0.52, 0.96); // blue
            g.add_color_stop_rgb(0.40, 0.92, 0.26, 0.21); // red
            g.add_color_stop_rgb(0.70, 0.98, 0.74, 0.02); // yellow
            g.add_color_stop_rgb(1.00, 0.20, 0.66, 0.33); // green
            let _ = cr.set_source(&g);
            round_stroke(cr, s * 0.17);
            cr.move_to(l, base);
            cr.curve_to(l + s * 0.05, cy - s * 0.02, cx - s * 0.17, apex, cx, apex);
            cr.curve_to(cx + s * 0.17, apex, r - s * 0.05, cy - s * 0.02, r, base);
            let _ = cr.stroke();
        }
        Agent::Custom => {
            src(cr, agent_color(agent), 1.0);
            cr.set_line_width(s * 0.12);
            cr.arc(cx, cy, s * 0.36, 0.0, TAU);
            let _ = cr.stroke();
            circle(cr, agent_color(agent), 1.0, cx, cy, s * 0.12);
        }
    }
}
