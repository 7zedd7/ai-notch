//! The right-click menu on Windows, drawn like the notch: Windows' own cannot have its looks.
use std::f64::consts::TAU;

use cairo::{Context, Format, ImageSurface, LineCap, LineJoin, LinearGradient};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT};
use windows_sys::Win32::UI::Controls::{HOVER_DEFAULT, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::config::{Config, Position, SLIDERS, SWITCHES, Theme, Tint, hsv_to_rgb};
use crate::lens::{Body, Glass};
use crate::mascot::rrect;
use crate::rail::{self, Pair, Shape};
use crate::sheet::{self, Canvas, DROPPED, Font, Ink, LEFT, Pen, Screen, Sheet, rgb};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Title(&'static str),
    Edge(&'static str, Position),
    Theme(&'static str, Theme),
    /// Opens the page with the looks of the theme, and closes it.
    Customize,
    Back,
    /// One of `SLIDERS`.
    Slider(usize),
    /// The colours of the glass, and to pick any other: all of one hue, from pale to full and from dark to bright, and the hue.
    Colors,
    Field,
    Hue,
    Reset,
    Switch(usize),
    Login,
    Quit,
    Line,
}

const MAIN: [Row; 19] = [
    Row::Title("Screen Edge"),
    Row::Edge("Top", Position::Top),
    Row::Edge("Bottom", Position::Bottom),
    Row::Edge("Left", Position::Left),
    Row::Edge("Right", Position::Right),
    Row::Line,
    Row::Title("Theme"),
    Row::Theme("Dark", Theme::Dark),
    Row::Theme("Frosted Glass", Theme::Frosted),
    Row::Theme("Glass", Theme::Glass),
    Row::Customize,
    Row::Line,
    Row::Switch(0),
    Row::Switch(1),
    Row::Switch(2),
    Row::Switch(3),
    Row::Line,
    Row::Login,
    Row::Quit,
];

const WIDTH: f64 = 248.0;
const PAD: f64 = 6.0;
/// The sliders: from where to where. That for the hue has no name before it.
const TRACK: Pair = (84.0, WIDTH - 22.0);
const HUES: Pair = (21.0, WIDTH - 21.0);
/// The field for the colours of a hue: from where to where, and how high.
const FIELD: (f64, f64, f64) = (14.0, WIDTH - 14.0, 96.0);
/// The colours: the middle of the first one, and from there to the next. The last one is any other.
const DOTS: Pair = (88.0, 23.0);
pub const ROUNDEST: i32 = 24;

impl Row {
    fn high(self) -> f64 {
        match self {
            Row::Line => 9.0,
            Row::Title(_) => 22.0,
            Row::Field => FIELD.2 + 8.0,
            Row::Reset => 38.0,
            _ => 24.0,
        }
    }

    fn does_something(self) -> bool {
        !matches!(self, Row::Line | Row::Title(_))
    }
}

/// Where a row begins.
fn top(rows: &[Row], at: usize) -> f64 {
    PAD + rows[..at].iter().map(|r| r.high()).sum::<f64>()
}

fn row_at(rows: &[Row], (x, y): Pair) -> Option<usize> {
    let hit = |i: &usize| (top(rows, *i)..top(rows, *i) + rows[*i].high()).contains(&y);
    (0..rows.len()).find(hit).filter(|i| rows[*i].does_something() && (0.0..WIDTH).contains(&x))
}

/// The page with the looks of this theme.
fn looks(theme: Theme, palette: bool) -> Vec<Row> {
    let mut rows = vec![Row::Back, Row::Line];
    if theme == Theme::Glass {
        rows.extend((0..SLIDERS.len() - 1).map(Row::Slider));
        rows.push(Row::Colors);
        if palette {
            rows.extend([Row::Field, Row::Hue]);
        }
    } else {
        rows.push(Row::Slider(SLIDERS.len() - 1));
    }
    rows.push(Row::Reset);
    rows
}

/// What the user wants. All but `Look` have closed the menu.
#[derive(PartialEq, Debug)]
pub enum Wish {
    Edge(Position),
    Theme(Theme),
    /// Other values for what is on the page "Customize".
    Look(Config),
    Switch(usize),
    Login,
    Quit,
    /// Only that the menu closes.
    Nothing,
}

/// The menu without what is behind it.
struct Picture {
    body: ImageSurface,
    glass: Option<Glass>,
    at: POINT,
}

pub struct Menu {
    pub sheet: Sheet,
    pub open: bool,
    rows: Vec<Row>,
    /// The field for any other colour is open.
    palette: bool,
    /// The colour there. Not only the one of the glass: black and grey would forget the hue.
    hsv: (f32, f32, f32),
    /// The row under the pointer, or that the arrow keys went to.
    on: Option<usize>,
    /// What the pointer holds: a slider, or the field.
    held: Option<Row>,
    /// Whether the notch starts at login.
    login: bool,
    /// What had the keyboard before.
    before: HWND,
    /// The notch it belongs to: where, its outline, and its edge or the corner it is bent around.
    notch: (Pair, Shape, Position),
    /// Its scale: smaller than that of the screen where it would not fit. It never scrolls.
    scale: f64,
    picture: Option<Picture>,
}

impl Menu {
    pub fn new() -> Option<Menu> {
        Some(Menu {
            sheet: Sheet::new(w!("ai-notch menu"), true)?,
            open: false,
            rows: Vec::new(),
            palette: false,
            hsv: (0.0, 0.0, 0.0),
            on: None,
            held: None,
            login: false,
            before: std::ptr::null_mut(),
            notch: ((0.0, 0.0), Shape::straight(rail::EMPTY), Position::Top),
            scale: 1.0,
            picture: None,
        })
    }

    /// Opens next to a notch with this outline there. `on`: its edge, or the corner it is bent around.
    pub fn show(&mut self, cfg: &Config, at: Pair, shape: Shape, on: Position, login: bool) {
        (self.rows, self.palette, self.hsv) = (MAIN.to_vec(), false, cfg.glass_color.to_hsv());
        (self.notch, self.open, self.on, self.held, self.login) = ((at, shape, on), true, None, None, login);
        self.draw(cfg); // first: until then it has the picture from the last time
        // SAFETY: plain calls on our own window. A menu has the keyboard, and closes when something else gets it.
        unsafe {
            self.before = GetForegroundWindow();
            ShowWindow(self.sheet.window, SW_SHOW);
            SetForegroundWindow(self.sheet.window);
        }
        self.put(true, false); // a window of its own forgets what it was given before it was there
    }

    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        self.picture = None;
        // SAFETY: plain calls.
        unsafe {
            let ours = GetForegroundWindow() == self.sheet.window;
            if self.held.take().is_some() {
                ReleaseCapture();
            }
            self.sheet.hide();
            if ours && !self.before.is_null() {
                SetForegroundWindow(self.before); // typing goes on where it was
            }
        }
    }

    pub fn draw(&mut self, cfg: &Config) {
        let Some(screen) = Screen::main() else { return };
        let (w, h) = (WIDTH, top(&self.rows, self.rows.len()) + PAD);
        let fit = (screen.area.1 / h).min(1.0);
        let (notch, shape, on) = self.notch;
        let scale = screen.scale * fit;
        self.scale = scale;
        let (at, _) = screen.pixels(beside((w * fit, h * fit), notch, shape, on, screen.area), (0.0, 0.0));
        self.sheet.set_glass(cfg.theme != Theme::Dark);
        let size = ((w * scale).round() as i32, (h * scale).round() as i32);
        let Ok(body) = ImageSurface::create(Format::ARgb32, size.0, size.1) else { return };
        let theme = sheet::theme(cfg);
        let Ok(cr) = Context::new(&body) else { return };
        cr.scale(scale, scale);
        if theme != Theme::Glass {
            rrect(&cr, 0.5, 0.5, w - 1.0, h - 1.0, 12.0);
            let (c, solid) = if theme == Theme::Dark { (rgb(0x17181d), 1.0) } else { (rgb(0x111216), 0.6) };
            cr.set_source_rgba(c.0, c.1, c.2, solid);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
        let glass = sheet::glass(cfg, Body::Menu, &body, scale);
        self.write(&cr, cfg, theme, w);
        drop(cr);
        self.picture = Some(Picture { body, glass, at });
        self.put(false, true);
    }

    /// Something else is behind it now, maybe.
    pub fn look(&mut self) -> bool {
        let Some(Picture { body, glass: Some(_), at }) = &self.picture else { return false };
        let changed = self.sheet.look(*at, (body.width(), body.height()));
        if changed {
            self.put(true, false);
        }
        changed
    }

    /// Shows the picture. `known`: what is behind it was just looked at. `new`: it has another place or outline.
    pub fn put(&mut self, known: bool, new: bool) {
        let Some(Picture { body, glass, at }) = &self.picture else { return };
        let size = (body.width(), body.height());
        let Some(canvas) = Canvas::new(size) else { return };
        let behind = glass.as_ref().and_then(|glass| self.sheet.through(glass, *at, size, known));
        if let Some(cr) = canvas.surface.as_ref().and_then(|s| Context::new(s).ok()) {
            for part in behind.iter().chain([body]) {
                let _ = cr.set_source_surface(part, 0.0, 0.0);
                let _ = cr.paint();
            }
        }
        canvas.surface.iter().for_each(|s| s.flush());
        self.sheet.show(&canvas, *at, glass.as_ref().filter(|_| new));
    }

    fn write(&self, cr: &Context, cfg: &Config, theme: Theme, w: f64) {
        let ink = Ink::of(theme, cfg);
        let pen = Pen { cr, scale: self.scale, shade: ink.shade };
        // on light glass, what is only a hint of white elsewhere has to be dark
        let hint = |alpha, dark| if ink.light { cr.set_source_rgba(0.0, 0.0, 0.0, dark) } else { cr.set_source_rgba(1.0, 1.0, 1.0, alpha) };
        let full = || cr.set_source_rgb(ink.text.0, ink.text.1, ink.text.2);
        let knob = |x: f64, y: f64| {
            cr.arc(x, y, 7.0, 0.0, TAU);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.fill();
        };
        for (i, row) in self.rows.iter().copied().enumerate() {
            let (y, high) = (top(&self.rows, i), row.high());
            if self.on == Some(i) && !matches!(row, Row::Reset | Row::Field | Row::Colors | Row::Hue) {
                rrect(cr, 5.0, y, w - 10.0, high, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
                let _ = cr.fill();
            }
            let say = |text, x: f64, color| pen.write(text, Font::Text, (x, y, w - x - 12.0, high), DT_LEFT, color);
            let mark = |round, on| tick(cr, (14.0, y + (high - 14.0) / 2.0), round, on, &ink);
            // an arrow to another page
            let arrow = |x: f64, back: f64| {
                cr.move_to(x - 2.0 * back, y + high / 2.0 - 4.0);
                cr.line_to(x + 2.0 * back, y + high / 2.0);
                cr.line_to(x - 2.0 * back, y + high / 2.0 + 4.0);
                full();
                cr.set_line_width(1.6);
                let _ = cr.stroke();
            };
            match row {
                Row::Line => {
                    cr.rectangle(12.0, y + 4.0, w - 24.0, 1.0);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.1);
                    let _ = cr.fill();
                }
                Row::Title(name) => say(name, 14.0, ink.title),
                Row::Edge(name, p) => {
                    mark(true, cfg.position == p);
                    say(name, 36.0, ink.text);
                }
                Row::Theme(name, t) => {
                    mark(true, cfg.theme == t);
                    say(name, 36.0, ink.text);
                }
                Row::Customize => {
                    say("Customize", 36.0, ink.text);
                    arrow(w - 20.0, 1.0);
                }
                Row::Back => {
                    pen.write("Customize", Font::Text, (36.0, y, w - 72.0, high), DT_CENTER, ink.text);
                    arrow(20.0, -1.0);
                }
                Row::Slider(i) => {
                    let (name, _, highest, value) = SLIDERS[i];
                    say(name, 14.0, ink.text);
                    let (from, to, y) = (TRACK.0, TRACK.1, y + high / 2.0);
                    let x = from + (to - from) * (*value(&mut cfg.clone()) as f64 / highest).clamp(0.0, 1.0);
                    for (end, rest) in [(to, true), (x, false)] {
                        rrect(cr, from, y - 2.0, end - from, 4.0, 2.0_f64.min((end - from) / 2.0));
                        if rest { hint(0.22, 0.25) } else { full() }
                        let _ = cr.fill();
                    }
                    knob(x, y);
                }
                Row::Colors => {
                    say("Color", 14.0, ink.text);
                    let own = cfg.glass_color.name().is_none();
                    let dot = |i: usize, r: f64| cr.arc(DOTS.0 + i as f64 * DOTS.1, y + high / 2.0, r, 0.0, TAU);
                    for (i, (_, tint)) in Tint::ALL.into_iter().enumerate() {
                        let (r, g, b) = rgb(tint.0);
                        dot(i, 8.0);
                        cr.set_source_rgb(r, g, b);
                        let _ = cr.fill();
                        dot(i, 9.0);
                        cr.set_source_rgba(1.0, 1.0, 1.0, if tint == cfg.glass_color { 1.0 } else { 0.25 });
                        cr.set_line_width(2.0);
                        let _ = cr.stroke();
                    }
                    let last = Tint::ALL.len();
                    let middle = (DOTS.0 + last as f64 * DOTS.1, y + high / 2.0);
                    for part in 0..24 {
                        let turn = |part: f64| (part / 24.0 - 0.25) * TAU;
                        let (r, g, b) = hsv_to_rgb((part as f32 / 24.0, 1.0, 1.0));
                        cr.arc(middle.0, middle.1, 7.5, turn(part as f64), turn(part as f64 + 1.1));
                        cr.set_source_rgb(r as f64, g as f64, b as f64);
                        cr.set_line_width(3.0);
                        let _ = cr.stroke();
                    }
                    let (r, g, b) = rgb(if own { cfg.glass_color.0 } else { 0xffffff });
                    dot(last, 5.0);
                    cr.set_source_rgb(r, g, b);
                    let _ = cr.fill();
                    dot(last, 9.5);
                    cr.set_source_rgba(1.0, 1.0, 1.0, if own { 1.0 } else { 0.25 });
                    cr.set_line_width(1.5);
                    let _ = cr.stroke();
                }
                Row::Field => self.field(cr, y + 4.0),
                Row::Hue => {
                    let (from, to, y) = (HUES.0, HUES.1, y + high / 2.0);
                    let all = LinearGradient::new(from, 0.0, to, 0.0);
                    for part in 0..=6 {
                        let (r, g, b) = hsv_to_rgb((part as f32 / 6.0, 1.0, 1.0));
                        all.add_color_stop_rgb(part as f64 / 6.0, r as f64, g as f64, b as f64);
                    }
                    rrect(cr, from - 7.0, y - 4.0, to - from + 14.0, 8.0, 4.0);
                    let _ = cr.set_source(&all);
                    let _ = cr.fill();
                    knob(from + (to - from) * self.hsv.0 as f64, y);
                }
                Row::Reset => {
                    rrect(cr, 12.0, y + 6.0, w - 24.0, 28.0, 8.0);
                    if self.on == Some(i) { hint(0.2, 0.2) } else { hint(0.12, 0.14) }
                    let _ = cr.fill();
                    pen.write("Reset", Font::Text, (12.0, y + 6.0, w - 24.0, 28.0), DT_CENTER, ink.text);
                }
                Row::Switch(i) => {
                    let (name, .., value) = SWITCHES[i];
                    mark(false, *value(&mut cfg.clone()));
                    say(name, 36.0, ink.text);
                }
                Row::Login => {
                    mark(false, self.login);
                    say("Start at Login", 36.0, ink.text);
                }
                Row::Quit => say("Quit", 36.0, ink.text),
            }
        }
    }

    /// All colours of one hue.
    fn field(&self, cr: &Context, y: f64) {
        let ((hue, s, v), (from, to, h)) = (self.hsv, FIELD);
        let w = to - from;
        rrect(cr, from, y, w, h, 8.0);
        let (r, g, b) = hsv_to_rgb((hue, 1.0, 1.0));
        cr.set_source_rgb(r as f64, g as f64, b as f64);
        let _ = cr.fill_preserve();
        for ((x1, y1), (first, last), c) in [((to, y), (1.0, 0.0), 1.0), ((from, y + h), (0.0, 1.0), 0.0)] {
            let shade = LinearGradient::new(from, y, x1, y1);
            shade.add_color_stop_rgba(0.0, c, c, c, first);
            shade.add_color_stop_rgba(1.0, c, c, c, last);
            let _ = cr.set_source(&shade);
            let _ = cr.fill_preserve();
        }
        cr.new_path();
        let at = ((s as f64 * w).clamp(8.0, w - 8.0), ((1.0 - v as f64) * h).clamp(8.0, h - 8.0));
        for (r, c) in [(7.0, 0.0), (5.5, 1.0)] {
            cr.arc(from + at.0, y + at.1, r, 0.0, TAU);
            cr.set_source_rgba(c, c, c, 0.4 + 0.6 * c);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
        }
    }

    /// Another page, or more on it.
    fn turn(&mut self, rows: Vec<Row>, cfg: &Config) {
        (self.rows, self.on) = (rows, None);
        self.draw(cfg);
    }

    /// Something happened on its window.
    pub fn on(&mut self, message: &MSG, cfg: &Config) -> Option<Wish> {
        if !self.open {
            return None;
        }
        let point = self.point(message);
        let before = self.on;
        let mut wish = None;
        match message.message {
            WM_MOUSEMOVE => match self.held {
                Some(row) => wish = self.pull(row, point, cfg),
                None => {
                    self.on = row_at(&self.rows, point);
                    sheet_leaves(self.sheet.window);
                }
            },
            WM_MOUSELEAVE => self.on = None,
            WM_LBUTTONDOWN => {
                let row = row_at(&self.rows, point).map(|i| self.rows[i]);
                let holds = |row: &Row| matches!(row, Row::Slider(_)) && point.0 > TRACK.0 - 10.0 || matches!(row, Row::Field | Row::Hue);
                if let Some(row) = row.filter(holds) {
                    self.held = Some(row);
                    // SAFETY: plain call on our own window.
                    unsafe { SetCapture(self.sheet.window) };
                    wish = self.pull(row, point, cfg);
                }
            }
            WM_LBUTTONUP if self.held.is_some() => {
                self.held = None;
                // SAFETY: we have it.
                unsafe { ReleaseCapture() };
            }
            DROPPED => self.held = None,
            WM_LBUTTONUP => match dot_at(&self.rows, point) {
                Some(i) if i == Tint::ALL.len() => {
                    self.palette = !self.palette;
                    self.turn(looks(Theme::Glass, self.palette), cfg);
                    return None;
                }
                Some(i) => wish = Some(Wish::Look(self.tinted(cfg, Tint::ALL[i].1))),
                None => wish = row_at(&self.rows, point).and_then(|i| self.pick(i, cfg)),
            },
            WM_KEYDOWN => match message.wParam as VIRTUAL_KEY {
                VK_ESCAPE => wish = Some(Wish::Nothing),
                key @ (VK_DOWN | VK_UP) => self.on = Some(next(&self.rows, self.on, key == VK_DOWN)),
                key @ (VK_LEFT | VK_RIGHT) => wish = self.on.and_then(|i| self.push(self.rows[i], key == VK_RIGHT, cfg)),
                VK_RETURN | VK_SPACE => wish = self.on.and_then(|i| self.pick(i, cfg)),
                _ => {}
            },
            LEFT => wish = Some(Wish::Nothing),
            _ => {}
        }
        if self.on != before && wish.is_none() && self.open {
            self.draw(cfg);
        }
        if !matches!(wish, None | Some(Wish::Look(_))) {
            self.close();
        }
        wish
    }

    fn point(&self, message: &MSG) -> Pair {
        let (x, y) = (message.lParam as i16, (message.lParam >> 16) as i16); // negative left of it, while it holds the mouse
        (x as f64 / self.scale, y as f64 / self.scale)
    }

    /// What the colour under the pointer is called.
    pub fn tells(&self, message: &MSG) -> Option<&'static str> {
        dot_at(&self.rows, self.point(message)).map(|i| Tint::ALL.get(i).map_or("any other", |(name, _)| name))
    }

    /// The pointer has moved what it holds there.
    fn pull(&mut self, row: Row, (x, y): Pair, cfg: &Config) -> Option<Wish> {
        let part = |x: f64, (from, to): Pair| ((x - from) / (to - from)).clamp(0.0, 1.0);
        let (hue, s, v) = self.hsv;
        self.hsv = match row {
            Row::Slider(i) => return Some(Wish::Look(slid(cfg, i, |_, highest| (part(x, TRACK) * highest).round() as i32))),
            Row::Field => {
                let top = top(&self.rows, self.rows.iter().position(|r| *r == row)?) + 4.0;
                (hue, part(x, (FIELD.0, FIELD.1)) as f32, 1.0 - part(y, (top, top + FIELD.2)) as f32)
            }
            _ => (part(x, HUES) as f32, s, v),
        };
        Some(Wish::Look(tinted(cfg, Tint::from_hsv(self.hsv))))
    }

    /// The same with the arrow keys.
    fn push(&mut self, row: Row, more: bool, cfg: &Config) -> Option<Wish> {
        let step = if more { 1 } else { -1 };
        match row {
            Row::Slider(i) => Some(Wish::Look(slid(cfg, i, |value, _| value + step))),
            Row::Colors => {
                let (n, now) = (Tint::ALL.len() as i32, Tint::ALL.iter().position(|(_, tint)| *tint == cfg.glass_color));
                let to = now.map_or(if more { 0 } else { n - 1 }, |i| (i as i32 + step).rem_euclid(n));
                Some(Wish::Look(self.tinted(cfg, Tint::ALL[to as usize].1)))
            }
            Row::Hue => {
                self.hsv.0 = (self.hsv.0 + 0.02 * step as f32).clamp(0.0, 1.0);
                Some(Wish::Look(tinted(cfg, Tint::from_hsv(self.hsv))))
            }
            _ => None,
        }
    }

    fn tinted(&mut self, cfg: &Config, tint: Tint) -> Config {
        self.hsv = tint.to_hsv();
        tinted(cfg, tint)
    }

    fn pick(&mut self, row: usize, cfg: &Config) -> Option<Wish> {
        match self.rows[row] {
            Row::Edge(_, p) => Some(Wish::Edge(p)),
            Row::Theme(_, t) => Some(Wish::Theme(t)),
            Row::Switch(i) => Some(Wish::Switch(i)),
            Row::Login => Some(Wish::Login),
            Row::Quit => Some(Wish::Quit),
            Row::Customize => {
                self.palette = false;
                self.turn(looks(sheet::theme(cfg), false), cfg);
                None
            }
            Row::Back => {
                self.turn(MAIN.to_vec(), cfg);
                None
            }
            Row::Reset => {
                let (mut new, mut old) = (*cfg, Config::default());
                for row in &self.rows {
                    match row {
                        Row::Slider(i) => *SLIDERS[*i].3(&mut new) = *SLIDERS[*i].3(&mut old),
                        Row::Colors => (new.glass_color, self.hsv) = (old.glass_color, old.glass_color.to_hsv()),
                        _ => {}
                    }
                }
                Some(Wish::Look(new))
            }
            Row::Slider(_) | Row::Colors | Row::Field | Row::Hue | Row::Line | Row::Title(_) => None,
        }
    }
}

/// With another value for one of `SLIDERS`: `to` gets the old and the highest one.
fn slid(cfg: &Config, i: usize, to: impl Fn(i32, f64) -> i32) -> Config {
    let (mut new, (.., highest, value)) = (*cfg, SLIDERS[i]);
    let now = value(&mut new);
    *now = to(*now, highest).clamp(0, highest as i32);
    new
}

/// With another colour for the glass, that shows: without any tint, it would not.
fn tinted(cfg: &Config, glass_color: Tint) -> Config {
    Config { glass_color, glass_tint: if cfg.glass_tint == 0 { 50 } else { cfg.glass_tint }, ..*cfg }
}

/// Which colour is at a place; the one after the last is "any other".
fn dot_at(rows: &[Row], (x, y): Pair) -> Option<usize> {
    let row = rows.iter().position(|r| *r == Row::Colors)?;
    let at = ((x - DOTS.0) / DOTS.1 + 0.5).floor();
    ((top(rows, row)..top(rows, row) + Row::Colors.high()).contains(&y) && at >= 0.0 && at <= Tint::ALL.len() as f64).then_some(at as usize)
}

/// Asks Windows to tell when the pointer leaves the window, or rests on it for as long as is usual.
pub fn sheet_leaves(window: HWND) {
    let mut ask = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_HOVER, hwndTrack: window, dwHoverTime: HOVER_DEFAULT };
    // SAFETY: plain call on our own window.
    unsafe { TrackMouseEvent(&mut ask) };
    sheet::hand(false);
}

/// The next row that does something, around the end too.
fn next(rows: &[Row], on: Option<usize>, down: bool) -> usize {
    let n = rows.len();
    let mut at = on.unwrap_or(if down { n - 1 } else { 0 });
    loop {
        at = (at + if down { 1 } else { n - 1 }) % n;
        if rows[at].does_something() {
            return at;
        }
    }
}

/// A box or a circle that is ticked or not.
fn tick(cr: &Context, (x, y): Pair, round: bool, on: bool, ink: &Ink) {
    rrect(cr, x + 0.5, y + 0.5, 13.0, 13.0, if round { 6.5 } else { 3.5 });
    if ink.light { cr.set_source_rgba(0.0, 0.0, 0.0, 0.45) } else { cr.set_source_rgba(1.0, 1.0, 1.0, 0.35) }
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    if !on {
        return;
    }
    let (r, g, b) = ink.text;
    cr.set_source_rgb(r, g, b);
    if round {
        cr.arc(x + 7.0, y + 7.0, 3.5, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    } else {
        cr.set_line_width(1.8);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        cr.move_to(x + 3.6, y + 7.2);
        cr.line_to(x + 6.0, y + 9.8);
        cr.line_to(x + 10.4, y + 4.4);
        let _ = cr.stroke();
    }
}

/// Where a menu of this size opens: on the side of the notch that is away from the edge, or inside of its bend; and always
/// on the screen.
fn beside(menu: Pair, at: Pair, shape: Shape, on: Position, area: Pair) -> Pair {
    let (w, h) = shape.bounds();
    let (x, y) = match on {
        _ if shape.bent() => (
            if rail::is_right(on) { at.0 + w - shape.leg.0 - menu.0 } else { at.0 + shape.leg.0 },
            if rail::is_bottom(on) { at.1 + h - shape.body.1 - menu.1 } else { at.1 + shape.body.1 },
        ),
        Position::Top => (at.0 + (w - menu.0) / 2.0, at.1 + h),
        Position::Bottom => (at.0 + (w - menu.0) / 2.0, at.1 - menu.1),
        Position::Left => (at.0 + w, at.1 + (h - menu.1) / 2.0),
        Position::Right => (at.0 - menu.0, at.1 + (h - menu.1) / 2.0),
    };
    (x.min(area.0 - menu.0).max(0.0), y.min(area.1 - menu.1).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_beside_the_notch_and_on_the_screen() {
        let (menu, area, small) = ((236.0, 400.0), (1280.0, 700.0), Shape::straight((100.0, 36.0)));
        assert_eq!(beside(menu, (590.0, 0.0), small, Position::Top, area), (522.0, 36.0));
        assert_eq!(beside(menu, (0.0, 664.0), small, Position::Bottom, area), (0.0, 264.0));
        assert_eq!(beside(menu, (1180.0, 10.0), small, Position::Right, area), (944.0, 0.0));
        let bent = Shape { body: (150.0, 36.0), leg: (51.0, 100.0) };
        assert_eq!(beside(menu, (0.0, 0.0), bent, Position::Left, area), (51.0, 36.0));
        assert_eq!(beside(menu, (1130.0, 600.0), bent, Position::Right, area), (993.0, 264.0));
        assert_eq!(beside((236.0, 900.0), (590.0, 0.0), small, Position::Top, area).1, 0.0);
    }

    #[test]
    fn the_arrow_keys_reach_every_row_that_does_something() {
        for rows in [MAIN.to_vec(), looks(Theme::Glass, true), looks(Theme::Dark, false)] {
            let mut seen = Vec::new();
            let mut at = None;
            for _ in 0..rows.iter().filter(|r| r.does_something()).count() {
                at = Some(next(&rows, at, true));
                seen.push(at.unwrap());
            }
            assert_eq!(seen, (0..rows.len()).filter(|i| rows[*i].does_something()).collect::<Vec<_>>());
            assert_eq!(next(&rows, at, true), seen[0]);
            assert_eq!(next(&rows, Some(seen[0]), false), *seen.last().unwrap());
        }
    }

    #[test]
    fn a_place_finds_its_row_and_colour() {
        for (i, row) in MAIN.iter().enumerate() {
            assert_eq!(row_at(&MAIN, (50.0, top(&MAIN, i) + 1.0)), row.does_something().then_some(i), "{row:?}");
        }
        assert_eq!([(50.0, 1.0), (-1.0, 40.0), (50.0, 9999.0)].map(|p| row_at(&MAIN, p)), [None; 3]);
        let rows = looks(Theme::Glass, false);
        let y = top(&rows, rows.iter().position(|r| *r == Row::Colors).unwrap()) + 12.0;
        assert_eq!([60.0, 88.0, 111.0, 226.0, 246.0].map(|x| dot_at(&rows, (x, y))), [None, Some(0), Some(1), Some(6), None]);
        assert_eq!(dot_at(&rows, (88.0, y - 24.0)), None);
    }

    #[test]
    fn a_colour_shows_and_sliders_keep_to_their_ends() {
        let cfg = Config::default();
        assert_eq!(tinted(&cfg, Tint(0xff8800)).glass_tint, 50);
        assert_eq!(tinted(&Config { glass_tint: 20, ..cfg }, Tint(0xff8800)).glass_tint, 20);
        assert_eq!((slid(&cfg, 5, |v, _| v - 1).corners, slid(&cfg, 0, |_, top| top as i32 + 9).glass_corners), (0, 24));
    }
}
