//! The notch on Windows: a window without a toolkit, filled by the same drawing code as on Linux.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::mem::{ManuallyDrop, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::process::ExitCode;
use std::ptr::{null, null_mut};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use cairo::{Context, Filter, Format, ImageSurface, Operator};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT, DT_RIGHT};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::{ABM_NEW, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::PCWSTR;
use windows_sys::w;

use crate::codex_watch;
use crate::config::{self, Config, Position, SLIDERS, SWITCHES, Theme};
use crate::drawer::{self, MORPH, OPEN, ease_out, headline, pick_rows};
use crate::indicator;
use crate::jump;
use crate::frames;
use crate::install;
use crate::lens::{Body, Glass};
use crate::mascot::{self, BLEED, Scene, rrect};
use crate::menu::{Menu, ROUNDEST, Wish, sheet_leaves};
use crate::paint::{self, scene_for, strip_scene};
use crate::presence::{self, App, Folder, Lock};
use crate::rail::{self, Pair, Shape, Strip};
use crate::setup;
use crate::sheet::{self, CLASS, Canvas, DROPPED, FRONT, Font, Ink, LEFT, LOST, MOVED, Pen, SHELL, Screen, Sheet, Tip, wide};
use crate::state::{Agent, DONE_FLASH, Event, Op, State, Store, StripIcon, fmt_elapsed};

/// Between two pictures of an animation (ms), and between two while the notch changes its shape.
const FRAME: i32 = 33;
const SMOOTH: i32 = 8;
/// An agent has told something: it is in the channel.
const TOLD: u32 = WM_APP + 1;
/// The window of the notch; its menu and its tooltip have others.
const NAME: PCWSTR = w!("ai-notch");
/// Codex has written something into a log: which one is in another channel.
pub const LOGGED: u32 = WM_APP + 7;
/// The user has started the notch again: that opens the drawer.
const AGAIN: u32 = WM_APP + 8;
/// How long until the next look at what is behind the glass (ms): at first, and at most while nothing changes there.
/// shortcut: Windows tells only of windows that come to the front, not when one shows something else; its desktop
/// duplication would, but keeps the graphics card busy with the whole screen.
const LOOK: (i32, i32) = (FRAME, 500);
/// So many can tell something at the same moment; the next one waits a little.
const PIPES: u32 = 4;
/// How often to look whether a session has gone silent (ms), while one works.
const STALE_CHECK: u32 = 60_000;
/// The drawer: how high its headline is, and a row with the space to the next one.
const HEAD: f64 = 30.0;
const LINE: f64 = 21.0;

/// Something that is drawn anew when it moves.
#[derive(Clone, Copy)]
enum What {
    /// An icon of the closed notch, with the dot for its state.
    Icon(StripIcon),
    /// The icon of one session, and what it does right now.
    Agent(Op, Agent, Instant),
    Doing(Op, Agent, Instant),
}

impl What {
    fn moves(self) -> bool {
        let fresh = |since: Instant| since.elapsed() < DONE_FLASH;
        match self {
            What::Icon(i) => i.live || i.status == Some(State::NeedsApproval) || i.since.is_some_and(fresh),
            What::Agent(op, _, since) | What::Doing(op, _, since) => match op {
                Op::Idle => false,
                Op::Done | Op::Error => fresh(since),
                _ => true,
            },
        }
    }

    /// As it is now, with `BLEED` around it.
    fn picture(self, size: (i32, i32), scale: f64) -> Option<ImageSurface> {
        match self {
            What::Icon(icon) => {
                let scene = strip_scene(icon.live, icon.status, icon.since);
                let picture = frames::picture(icon.agent, scene, size, scale)?;
                // the alert mascot already jumps and shows "!", so no amber dot on top of it
                match icon.status.filter(|_| scene != Scene::Alert) {
                    Some(state) => paint::dotted(&picture, size, scale, state),
                    None => Some(picture),
                }
            }
            What::Agent(op, agent, since) => frames::picture(agent, scene_for(op, since), size, scale),
            What::Doing(op, agent, since) => {
                let px = |len: i32| ((len + 2 * BLEED) as f64 * scale).ceil() as i32;
                let picture = ImageSurface::create(Format::ARgb32, px(size.0), px(size.1)).ok()?;
                picture.set_device_scale(scale, scale);
                let cr = Context::new(&picture).ok()?;
                cr.translate(BLEED as f64, BLEED as f64);
                let t = since.elapsed().as_secs_f64();
                indicator::draw_op(&cr, size.0 as f64, size.1 as f64, op, agent, t, t);
                Some(picture)
            }
        }
    }
}

struct Item {
    what: What,
    /// Where its picture goes (pixels of the screen).
    place: (f64, f64),
    size: (i32, i32),
    /// Its picture, once it holds still: drawing that again in every frame costs more than all that moves.
    still: Option<ImageSurface>,
}

impl Item {
    fn new(what: What, middle: Pair, size: (i32, i32), scale: f64) -> Item {
        let start = |middle: f64, len: i32| ((middle - len as f64 / 2.0 - BLEED as f64) * scale).round();
        Item { what, place: (start(middle.0, size.0), start(middle.1, size.1)), size, still: None }
    }
}

/// Everything that stays the same while the icons move.
struct Layout {
    canvas: Canvas,
    /// The notch without what moves and what is behind it.
    body: ImageSurface,
    /// What it is made of, if that is glass, and what one sees through it.
    glass: Option<Glass>,
    behind: Option<ImageSurface>,
    /// Its place or outline is not on the screen yet.
    new: bool,
    at: POINT,
    scale: f64,
    items: Vec<Item>,
}

/// On the way to another shape, or around a corner from one icon to another.
struct Morph {
    start: Instant,
    from: Shape,
    turning: Option<(f64, f64)>,
}

/// A drag: how far along the rim of the screen the middle of the notch is from the pointer, and from there to the rim.
type Grip = (f64, Pair);

struct Notch {
    sheet: Sheet,
    menu: Menu,
    tip: Tip,
    store: Store,
    cfg: Config,
    icons: Vec<StripIcon>,
    layout: Option<Layout>,
    apps: Vec<App>,
    /// Agents that have a window, and its process.
    windows: Vec<(Agent, u32)>,
    /// Tells when there is a new folder in the user's own: maybe that of an agent. And those of agents that are connected.
    home: Option<Folder>,
    connected: Vec<&'static str>,
    /// Reads Codex's logs, and what it found there.
    codex: Option<Rc<codex_watch::Watcher>>,
    logged: Sender<PathBuf>,
    heard: Rc<RefCell<Vec<Event>>>,
    /// Processes of sessions and apps, and what tells that they ended.
    alive: Vec<(u32, HANDLE)>,
    /// The timer for silent sessions runs.
    checking: bool,
    /// Its outline now, and which icon is in the corner if it is bent around one; and the same for what it is heading to.
    cur: Shape,
    turn: Option<f64>,
    goal: (Shape, Option<f64>),
    morph: Option<Morph>,
    expanded: bool,
    /// The drawer has opened so far that its rows are there.
    listed: bool,
    /// The sessions the rows show now, from the top; and how many there would be to show.
    shown: Vec<String>,
    active: usize,
    /// The row under the pointer.
    hover: Option<usize>,
    /// Where the pointer was when a click opened or closed the drawer.
    toggled_at: (i32, i32),
    /// The session whose row was clicked last, and whether its window was found.
    jumped: Option<(String, bool)>,
    /// Where the button went down on the notch, and what the pointer drags since then.
    held: Option<POINT>,
    grip: Option<Grip>,
    /// An app fills the screen.
    covered: bool,
    /// When the icons went on last, and the second that the drawer shows.
    stepped: Instant,
    second: u64,
    /// When it looked at what is behind the glass, and how long until the next time (ms).
    looked: Instant,
    pause: i32,
    /// What is in the config file: moving a slider does not write that each time.
    saved: Config,
}

impl Notch {
    /// Its icons and its place.
    fn rest(&self) -> Strip {
        let Config { position: on, offset, margin, .. } = self.cfg;
        let (size, _) = self.icon_size();
        let widths = self.icons.iter().map(|i| self.icon_width(i) as f64).collect();
        Strip { widths, size: size as f64, on, offset, margin: margin as f64 }
    }

    fn icon_size(&self) -> (i32, i32) {
        if self.cfg.large_icons { (40, 60) } else { (30, 45) }
    }

    /// Sprite icons are wider than tall: they get a wider slot so they are not shrunk.
    fn icon_width(&self, icon: &StripIcon) -> i32 {
        let (size, broad) = self.icon_size();
        if mascot::wide(icon.agent) { broad } else { size }
    }

    /// The size of the open drawer: higher when it has more to say.
    fn open_size(&self) -> Pair {
        let note = if drawer::note(self.active, self.shown.len()).is_some() { LINE } else { 0.0 };
        (OPEN.0, OPEN.1.max(HEAD + self.shown.len() as f64 * LINE + note + 8.0))
    }

    fn opened(&self) -> Option<Pair> {
        self.expanded.then(|| self.open_size())
    }

    fn wanted(&self) -> (Shape, Option<f64>) {
        match self.opened() {
            Some(size) => (Shape::straight(size), None),
            None => self.rest().wanted(self.grip.is_some()),
        }
    }

    /// Changes its shape to the one its state calls for, starting from wherever it is now, so that a click (or a new state)
    /// on the way reverses smoothly.
    fn retarget(&mut self) {
        let (shape, turn) = self.wanted();
        let goal = (shape, turn.filter(|_| shape.bent() || self.turn.is_some())); // straight, it only ends a turn
        if goal != self.goal || self.grip.is_some() {
            self.goal = goal;
            // hidden, it reappears at the right size; dragged, it follows the pointer
            if self.layout.is_none() || self.grip.is_some() {
                self.arrive();
            } else {
                // all that it passes over, looked at once: that is too slow for each picture on the way
                if let Some((at, size)) = self.way() {
                    self.sheet.look(at, size);
                }
                self.morph = Some(Morph { start: Instant::now(), from: self.cur, turning: self.turn.zip(goal.1) });
                self.turn = goal.1;
            }
        }
        self.arrange();
    }

    /// The pixels from where it is to where it is going, if it is made of glass.
    fn way(&self) -> Option<(POINT, (i32, i32))> {
        let (now, screen) = (self.layout.as_ref().filter(|l| l.glass.is_some())?, Screen::main()?);
        let goal = self.goal.0.tidy();
        let (to, size) = screen.pixels(self.rest().seat(goal, goal.bent(), screen.area), goal.bounds());
        let (x, y) = (now.at.x.min(to.x), now.at.y.min(to.y));
        let (right, low) = ((now.at.x + now.canvas.size.0).max(to.x + size.0), (now.at.y + now.canvas.size.1).max(to.y + size.1));
        Some((POINT { x, y }, (right - x, low - y)))
    }

    fn arrive(&mut self) {
        let (shape, turn) = self.goal;
        self.cur = shape;
        self.turn = turn.filter(|_| shape.bent() || self.grip.is_some());
        self.goal = (shape, self.turn);
        self.morph = None;
        self.listed = self.expanded;
    }

    /// One picture further on that way.
    fn glide(&mut self) {
        let Some(Morph { start, from, turning }) = &self.morph else { return };
        let t = start.elapsed().as_secs_f64() / MORPH.as_secs_f64();
        if t >= 1.0 {
            self.arrive();
        } else if let Some((from, to)) = turning {
            let turn = from + (to - from) * ease_out(t);
            self.turn = Some(turn);
            self.cur = self.rest().bend(turn).shape;
        } else {
            self.cur = from.to(self.goal.0, ease_out(t));
        }
        self.arrange();
    }

    fn visible(&self) -> bool {
        let empty = self.icons.is_empty() && self.shown.is_empty() && !self.expanded;
        !(empty && self.cfg.hide_when_idle) && !(self.covered && !self.cfg.over_fullscreen)
    }

    /// Puts everything where it belongs for the outline the notch has now.
    fn arrange(&mut self) {
        let hidden = self.layout.is_none();
        self.sheet.set_glass(self.cfg.theme != Theme::Dark);
        self.layout = if self.visible() { self.lay_out() } else { None };
        let known = self.morph.is_some();
        self.see(known);
        self.draw();
        if self.layout.is_none() {
            self.sheet.hide();
            self.menu.close();
            self.tip.hide();
        } else if hidden {
            // SAFETY: plain call on our own window. Above what came to the front meanwhile.
            unsafe { SetWindowPos(self.sheet.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        }
    }

    /// Looks through the glass. `known`: at what was behind it the last time.
    fn see(&mut self, known: bool) {
        if let Some(Layout { canvas, glass: Some(glass), behind, at, .. }) = &mut self.layout {
            *behind = self.sheet.through(glass, *at, canvas.size, known);
        }
    }

    /// Time for another look at what is behind the glass. Whether that has changed.
    fn look_behind(&mut self) -> bool {
        self.looked = Instant::now();
        let Some(Layout { canvas, glass: Some(_), at, new: false, .. }) = &mut self.layout else { return false };
        let (at, size) = (*at, canvas.size);
        let mut changed = self.sheet.look(at, size);
        if self.sheet.sees_itself(canvas, at) {
            self.arrange();
            return false;
        }
        if changed {
            self.see(true);
        }
        changed |= self.menu.look();
        self.pause = if changed { LOOK.0 } else { (self.pause * 2).min(LOOK.1) };
        changed
    }

    /// Shows what the agents and their apps do now.
    fn refresh(&mut self) {
        let mut open = Vec::new();
        for i in 0..self.apps.len() {
            let running = match self.apps[i].lock() {
                Lock::None => false,
                Lock::File => true,
                Lock::Process(pid) => self.watch(pid),
            };
            open.extend(running.then_some(self.apps[i].agent));
        }
        open.extend(self.windows.iter().map(|(agent, _)| *agent));
        let icons = self.store.strip(|agent| open.contains(&agent));
        let ranked = self.store.ranked();
        let active: Vec<_> = ranked.into_iter().filter(|s| s.state != State::Idle).collect();
        let count = active.len();
        if !self.expanded {
            self.shown.clear(); // nobody sees the rows: most urgent first
        }
        self.shown = pick_rows(active, &self.shown).iter().map(|s| s.session_id.clone()).collect();
        // an app's folder tells about files that say nothing to us, too
        if icons != self.icons || self.expanded || count != self.active || self.layout.is_none() || self.goal != self.wanted() {
            (self.icons, self.active) = (icons, count);
            self.retarget();
        }
        if self.store.any_running() != self.checking {
            self.checking = !self.checking;
            // SAFETY: plain calls on our own window.
            unsafe {
                if self.checking { SetTimer(self.sheet.window, 1, STALE_CHECK, None) } else { KillTimer(self.sheet.window, 1) as usize }
            };
        }
    }

    fn ingest(&mut self, event: Event) {
        // Codex's hook tells about every question, also those that its own reviewer answers
        if event.agent == Agent::Codex && event.state == State::NeedsApproval {
            let asks = self.codex.as_ref().is_none_or(|codex| codex.asks_user(&event.session_id));
            self.hear();
            if !asks {
                return;
            }
        }
        let pid = event.pid;
        if self.store.apply(event, Instant::now()) && self.cfg.sound {
            chime();
        }
        if let Some(pid) = pid.filter(|pid| !self.watch(*pid)) {
            self.store.remove_pid(pid); // already gone
        }
        self.refresh();
    }

    /// Takes in what Codex's logs say.
    fn hear(&mut self) {
        for event in self.heard.take() {
            self.ingest(event);
        }
    }

    fn follow_codex(&mut self) {
        if self.codex.is_none() {
            let heard = self.heard.clone();
            self.codex = codex_watch::start(self.sheet.window, self.logged.clone(), move |event| heard.borrow_mut().push(event));
        }
    }

    /// Looks which agents have a window, and whether one of them is not connected yet.
    fn look_for_agents(&mut self) {
        let mut windows = presence::windows();
        windows.retain(|(_, pid)| self.watch(*pid));
        if windows != self.windows {
            self.windows = windows;
            self.refresh();
        }
        let there = install::home().map(|home| install::agents(&home)).unwrap_or_default();
        if there != self.connected {
            if there.iter().any(|agent| !self.connected.contains(agent))
                && let Err(e) = install::install(false)
            {
                eprintln!("ai-notch: could not connect every agent: {e}");
            }
            self.connected = there;
            self.follow_codex();
        }
    }

    /// Asks to be told when this process ends. False if it has already.
    fn watch(&mut self, pid: u32) -> bool {
        if !self.alive.iter().any(|(known, _)| *known == pid) {
            // shortcut: Windows waits for 63 things at once; a session beyond that stays until it is silent for long
            if self.alive.len() + self.apps.len() + 3 > 63 {
                return true;
            }
            let Some(end) = presence::end_of(pid) else { return false };
            self.alive.push((pid, end));
        }
        true
    }

    /// The thing with this number, of those `listen` waits for, has happened.
    fn noticed(&mut self, at: usize) {
        if let Some(app) = self.apps.get(at) {
            app.folder.rearm();
        } else if at - self.apps.len() < self.alive.len() {
            let (pid, end) = self.alive.swap_remove(at - self.apps.len());
            // SAFETY: from `end_of`, and nobody else has it.
            unsafe { CloseHandle(end) };
            self.store.remove_pid(pid);
            self.windows.retain(|(_, of)| *of != pid);
        } else if let Some(home) = &self.home {
            home.rearm();
            self.look_for_agents();
        }
        self.refresh();
    }

    fn lay_out(&self) -> Option<Layout> {
        let screen = Screen::main()?;
        let (rest, shape, on) = (self.rest(), self.cur.tidy(), self.cfg.position);
        let (w, h) = shape.bounds();
        let (at, pixels) = screen.pixels(rest.seat(shape, self.turn.is_some() || shape.bent(), screen.area), (w, h));
        let scale = screen.scale;
        let body = ImageSurface::create(Format::ARgb32, pixels.0, pixels.1).ok()?;
        let cr = Context::new(&body).ok()?;
        cr.scale(pixels.0 as f64 / w, pixels.1 as f64 / h);
        let (near, theme, corner) = (self.cfg.corners.clamp(0, ROUNDEST) as f64, sheet::theme(&self.cfg), rest.corner().0);
        if theme == Theme::Glass {
        } else if shape.bent() {
            paint::bent(&cr, (w, h), corner, shape, near, theme == Theme::Dark);
        } else {
            paint::straight(&cr, (w, h), on, near, theme == Theme::Dark);
        }
        let made_of = Body::Notch(shape, if shape.bent() { corner } else { on });
        let glass = sheet::glass(&self.cfg, made_of, &body, scale);
        let ink = Ink::of(theme, &self.cfg);
        let pen = Pen { cr: &cr, scale, shade: ink.shade };
        let mut items = Vec::new();
        if self.expanded {
            self.write_head(&pen, &ink, w, &mut items);
            if self.listed {
                self.write_rows(&pen, &ink, w, &mut items);
            }
        } else if self.icons.is_empty() {
            pen.write("No agents", Font::Text, (0.0, 0.0, w, h), DT_CENTER, ink.dim);
        } else {
            let (size, _) = self.icon_size();
            for (icon, middle) in self.icons.iter().zip(rest.icons(self.turn, (w, h))) {
                items.push(Item::new(What::Icon(*icon), middle, (self.icon_width(icon), size), scale));
            }
        }
        drop(cr);
        Some(Layout { canvas: Canvas::new(pixels)?, body, glass, behind: None, new: true, at, scale, items })
    }

    /// The headline of the drawer, in its middle: icon, title, what it waits for, what it does, and the dot for "done".
    fn write_head(&self, pen: &Pen, ink: &Ink, w: f64, items: &mut Vec<Item>) {
        let (cr, scale) = (pen.cr, pen.scale);
        let ranked = self.store.ranked();
        let head = headline(&ranked);
        let top = ranked.first().map(|s| (s.state.op(s.tool_name.as_deref()), s.agent, s.since));
        let title = wide(&head.title, Font::Text, scale).min(160.0);
        let badge = head.badge.as_deref().map(|b| (b, wide(b, Font::Small, scale).min(100.0) + 12.0));
        const GAP: f64 = 7.0;
        let whole = title
            + if top.is_some() { 20.0 + GAP } else { 0.0 }
            + badge.map_or(0.0, |(_, wide)| wide + GAP)
            + if self.active > 0 { 22.0 + GAP } else { 0.0 }
            + if head.done { 6.0 + GAP } else { 0.0 };
        let (mut x, y) = (((w - whole) / 2.0).max(4.0), HEAD / 2.0);
        if let Some((op, agent, since)) = top {
            items.push(Item::new(What::Agent(op, agent, since), (x + 10.0, y), (20, 20), scale));
            x += 20.0 + GAP;
        }
        pen.write(&head.title, Font::Text, (x, 0.0, title, HEAD), DT_LEFT, ink.text);
        x += title + GAP;
        if let Some((text, wide)) = badge {
            rrect(cr, x, y - 8.0, wide, 16.0, 6.0);
            let ((r, g, b), solid, color) = if ink.light { (ink.approval, 1.0, (1.0, 1.0, 1.0)) } else { (indicator::AMBER, 0.16, ink.approval) };
            cr.set_source_rgba(r, g, b, solid);
            let _ = cr.fill();
            let shade = pen.shade.filter(|_| !ink.light);
            Pen { cr, scale, shade }.write(text, Font::Small, (x + 6.0, y - 8.0, wide - 12.0, 16.0), DT_LEFT, color);
            x += wide + GAP;
        }
        if let Some((op, agent, since)) = top.filter(|_| self.active > 0) {
            items.push(Item::new(What::Doing(op, agent, since), (x + 11.0, y), (22, 16), scale));
            x += 22.0 + GAP;
        }
        if head.done {
            let (r, g, b) = indicator::GREEN;
            cr.set_source_rgb(r, g, b);
            cr.arc(x + 3.0, y, 3.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
    }

    /// The sessions, one in a row, and the note below them.
    fn write_rows(&self, pen: &Pen, ink: &Ink, w: f64, items: &mut Vec<Item>) {
        let (cr, scale) = (pen.cr, pen.scale);
        let now = Instant::now();
        let high = LINE - 3.0;
        for (i, id) in self.shown.iter().enumerate() {
            let (Some(s), y) = (self.store.sessions.get(id), HEAD + i as f64 * LINE) else { continue };
            if self.hover == Some(i) {
                rrect(cr, 8.0, y - 1.0, w - 16.0, high + 2.0, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
                let _ = cr.fill();
            }
            let lost = self.jumped.as_ref().is_some_and(|(session, found)| session == id && !found);
            let (status, color) = match s.state {
                _ if lost => (drawer::LOST.to_string(), ink.text),
                State::NeedsApproval => (drawer::status(s), ink.approval),
                State::Error => (drawer::status(s), ink.error),
                State::Done => (drawer::status(s), ink.done),
                _ => (drawer::status(s), ink.dim),
            };
            items.push(Item::new(What::Agent(s.state.op(s.tool_name.as_deref()), s.agent, s.since), (27.0, y + high / 2.0), (26, 18), scale));
            let time = (w - 14.0 - 42.0, 42.0);
            pen.write(&fmt_elapsed(s.elapsed(now)), Font::Mono, (time.0, y, time.1, high), DT_RIGHT, ink.dim);
            let says = wide(&status, Font::Text, scale).min(130.0);
            pen.write(&status, Font::Text, (time.0 - 8.0 - says, y, says, high), DT_LEFT, color);
            let name = s.folder().unwrap_or(s.agent.label());
            pen.write(name, Font::Text, (48.0, y, time.0 - 16.0 - says - 48.0, high), DT_LEFT, ink.text);
        }
        if let Some((note, middle)) = drawer::note(self.active, self.shown.len()) {
            let y = HEAD + self.shown.len() as f64 * LINE;
            pen.write(&note, Font::Text, (14.0, y, w - 28.0, high), if middle { DT_CENTER } else { DT_LEFT }, ink.dim);
        }
    }

    fn draw(&mut self) {
        let Some(Layout { canvas, body, glass, behind, new, at, scale, items }) = &mut self.layout else { return };
        let Some(surface) = &canvas.surface else { return };
        let Ok(cr) = Context::new(surface) else { return };
        cr.set_operator(Operator::Source);
        for part in behind.iter().chain([&*body]) {
            let _ = cr.set_source_surface(part, 0.0, 0.0);
            let _ = cr.paint();
            cr.set_operator(Operator::Over);
        }
        for Item { what, place, size, still } in items {
            let settled = !what.moves(); // before the picture is made, so that it is the last one
            let Some(picture) = still.clone().or_else(|| what.picture(*size, *scale)) else { continue };
            if settled {
                *still = Some(picture.clone());
            }
            cr.save().ok();
            cr.translate(place.0, place.1);
            cr.scale(*scale, *scale); // the picture knows its own scale: pixel for pixel
            let _ = cr.set_source_surface(&picture, 0.0, 0.0);
            cr.source().set_filter(Filter::Nearest);
            let _ = cr.paint();
            cr.restore().ok();
        }
        drop(cr);
        surface.flush();
        self.sheet.show(canvas, *at, glass.as_ref().filter(|_| *new));
        *new = false;
    }

    fn moves(&self) -> bool {
        self.layout.is_some() && (self.morph.is_some() || self.store.animating(Instant::now()))
    }

    /// How long until the next picture, or the next look behind the glass (ms). None while there is nothing to do.
    fn pace(&self) -> Option<i32> {
        let glass = self.layout.as_ref()?.glass.is_some();
        match () {
            _ if self.morph.is_some() => Some(SMOOTH),
            _ if self.moves() => Some(FRAME),
            _ => glass.then_some(self.pause),
        }
    }

    /// The time for the next picture has come.
    fn step(&mut self) {
        let moves = self.moves();
        if moves && self.stepped.elapsed().as_millis() as i32 >= FRAME - SMOOTH {
            self.stepped = Instant::now();
            frames::step();
        }
        if self.morph.is_some() {
            return self.glide();
        }
        // the times in the rows only need a refresh when the second changes
        let second = self.shown.iter().filter_map(|id| Some(self.store.sessions.get(id)?.elapsed(Instant::now()).as_secs())).sum();
        if self.listed && second != self.second {
            self.second = second;
            return self.arrange();
        }
        let changed = self.looked.elapsed().as_millis() as i32 >= self.pause - SMOOTH && self.look_behind();
        if moves || changed {
            self.draw();
        }
    }

    /// What the thing under the pointer is called: an icon, or an agent whose row says the name of its folder.
    fn tells(&self, at: POINT) -> Option<&'static str> {
        if let Some(row) = self.row_at(at) {
            return Some(self.store.sessions.get(self.shown.get(row)?)?.agent.label());
        }
        let layout = self.layout.as_ref().filter(|_| !self.expanded && self.morph.is_none())?;
        let (x, y) = ((at.x - layout.at.x) as f64 / layout.scale, (at.y - layout.at.y) as f64 / layout.scale);
        layout.items.iter().find_map(|item| {
            let start = |place: f64| place / layout.scale + BLEED as f64;
            let (left, top) = (start(item.place.0), start(item.place.1));
            let hit = (left..left + item.size.0 as f64).contains(&x) && (top..top + item.size.1 as f64).contains(&y);
            match item.what {
                What::Icon(icon) if hit => Some(icon.agent.label()),
                _ => None,
            }
        })
    }

    /// The drawer's row at a pixel of the screen. None for a pointer that has not moved since it opened the drawer: that
    /// click is meant to close it again.
    fn row_at(&self, at: POINT) -> Option<usize> {
        let layout = self.layout.as_ref().filter(|_| self.listed && self.morph.is_none() && (at.x, at.y) != self.toggled_at)?;
        let (x, y) = ((at.x - layout.at.x) as f64 / layout.scale, (at.y - layout.at.y) as f64 / layout.scale);
        let row = ((y - HEAD + 1.0) / LINE).floor();
        ((8.0..OPEN.0 - 8.0).contains(&x) && row >= 0.0 && row < self.shown.len() as f64).then_some(row as usize)
    }

    fn point_at(&mut self, row: Option<usize>) {
        sheet::hand(row.is_some());
        self.tip.hide();
        if row != self.hover {
            self.hover = row;
            self.arrange();
        }
    }

    fn click(&mut self, at: POINT) {
        if let Some(id) = self.row_at(at).and_then(|row| self.shown.get(row).cloned()) {
            let found = self.store.sessions.get(&id).is_some_and(jump::to);
            self.jumped = Some((id, found));
            if found { self.expand(false) } else { self.arrange() }
        } else if self.morph.is_none() || self.jumped.as_ref().is_none_or(|(_, found)| !found) {
            // else it is the second half of a double click on a row: the first is closing the drawer
            self.toggled_at = (at.x, at.y);
            self.expand(!self.expanded);
        }
    }

    /// Opens or closes the drawer. Closing it means the finished sessions were seen.
    fn expand(&mut self, open: bool) {
        self.expanded = open;
        self.hover = None;
        sheet::hand(false);
        if open {
            self.jumped = None;
        } else {
            self.listed = false;
            self.store.acknowledge();
        }
        self.refresh();
        self.retarget();
    }

    /// Moves the notch along the rim of the screen with the pointer that holds it, around the corners too.
    fn drag(&mut self, from: POINT, to: POINT) {
        let Some(screen) = Screen::main() else { return };
        let area = screen.area;
        let (grip, to_rim) = match self.grip {
            Some(grip) => grip,
            None => {
                // SAFETY: plain query.
                let slack = unsafe { GetSystemMetrics(SM_CXDRAG) }.max((4.0 * screen.scale) as i32);
                if (to.x - from.x).abs().max((to.y - from.y).abs()) <= slack {
                    return;
                }
                let (x, y) = screen.point(from);
                let to_rim = match self.cfg.position {
                    _ if self.cur.tidy().bent() => (0.0, 0.0),
                    Position::Top => (0.0, -y),
                    Position::Right => (area.0 - x, 0.0),
                    Position::Bottom => (0.0, area.1 - y),
                    Position::Left => (-x, 0.0),
                };
                self.hover = None;
                sheet::hand(false);
                (self.rest().along(area, self.opened()) - rail::nearest((x + to_rim.0, y + to_rim.1), area), to_rim)
            }
        };
        self.grip = Some((grip, to_rim));
        let (x, y) = screen.point(to);
        (self.cfg.position, self.cfg.offset) = rail::place(rail::nearest((x + to_rim.0, y + to_rim.1), area) + grip, area);
        self.retarget();
    }

    /// The button is up, or somebody else has the mouse now. Whether it was a drag.
    fn drop(&mut self) -> bool {
        self.held = None;
        let dragged = self.grip.take().is_some();
        if dragged {
            (self.cfg.position, self.cfg.offset) = self.rest().let_go(Screen::main().map(|s| s.area), self.opened());
            config::save("position", format!("{:?}", self.cfg.position.key()));
            config::save("offset", self.cfg.offset);
            self.retarget(); // no icon stays halfway around a corner
        }
        dragged
    }

    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::Edge(p) => {
                (self.cfg.position, self.cfg.offset) = (p, 0);
                config::save("position", format!("{:?}", p.key()));
                config::save("offset", 0);
                self.retarget();
            }
            Wish::Theme(t) => {
                self.cfg.theme = t;
                config::save("theme", format!("{:?}", t.key()));
                self.arrange();
            }
            Wish::Look(cfg) => {
                self.cfg = cfg;
                self.menu.draw(&self.cfg);
                self.arrange();
            }
            Wish::Switch(i) => {
                let (_, key, saved, value) = SWITCHES[i];
                let on = !*value(&mut self.cfg);
                *value(&mut self.cfg) = on;
                config::save(key, saved[on as usize]);
                if key == "sound" && on {
                    chime(); // that's the one
                }
                self.retarget();
            }
            Wish::Login => {
                // ask Windows, not the tick: that is only as fresh as the last time the menu opened
                if let Err(e) = setup::start_at_login(!setup::starts_at_login()) {
                    eprintln!("ai-notch: cannot change start at login: {e}");
                }
            }
            // SAFETY: plain call on our own window.
            Wish::Quit => unsafe {
                DestroyWindow(self.sheet.window);
            },
            Wish::Nothing => {}
        }
    }

    /// Writes what was changed on the page "Customize" to the config file.
    fn keep(&mut self) {
        let mut old = std::mem::replace(&mut self.saved, self.cfg);
        for (_, key, _, value) in SLIDERS {
            if value(&mut old) != value(&mut self.cfg) {
                config::save(key, *value(&mut self.cfg));
            }
        }
        if old.glass_color != self.cfg.glass_color {
            config::save("glass_color", format!("\"{}\"", self.cfg.glass_color));
        }
    }

    /// Something happened on the notch.
    fn on(&mut self, message: &MSG) {
        if matches!(message.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            self.tip.hide();
        }
        match message.message {
            WM_MOUSEHOVER if self.held.is_none() && !self.menu.open => {
                let tells = self.tells(message.pt);
                self.tip.say(tells, message.pt);
            }
            LOST => self.draw(),
            WM_LBUTTONDOWN if self.menu.open => self.menu.close(),
            WM_LBUTTONDOWN => {
                self.held = Some(message.pt);
                // SAFETY: plain call on our own window.
                unsafe { SetCapture(self.sheet.window) };
            }
            WM_MOUSEMOVE => match self.held {
                Some(from) => self.drag(from, message.pt),
                None => {
                    sheet_leaves(self.sheet.window);
                    let row = self.row_at(message.pt);
                    self.point_at(row);
                }
            },
            WM_MOUSELEAVE => self.point_at(None),
            WM_LBUTTONUP if self.held.is_some() => {
                if !self.drop() {
                    self.click(message.pt);
                }
                // SAFETY: we have it.
                unsafe { ReleaseCapture() };
            }
            DROPPED if self.held.is_some() => {
                self.drop();
            }
            WM_RBUTTONUP if self.menu.open => self.menu.close(),
            WM_RBUTTONUP if self.held.is_none() => {
                if let Some(screen) = Screen::main() {
                    let (rest, shape) = (self.rest(), self.cur.tidy());
                    let (corner, _) = rest.corner();
                    let on = if shape.bent() { corner } else { self.cfg.position };
                    self.menu.show(&self.cfg, rest.seat(shape, shape.bent(), screen.area), shape, on, setup::starts_at_login());
                }
            }
            WM_TIMER => {
                if self.store.expire_stale(Instant::now()) {
                    self.refresh();
                }
            }
            _ => {}
        }
    }

    /// Another window is in front, or changed its size: hides the notch under one that fills the screen.
    fn look(&mut self) {
        self.pause = LOOK.0; // there may be something else behind the glass
        let covered = is_covered();
        if covered != self.covered {
            self.covered = covered;
            self.retarget();
        }
    }
}

/// Whether the window in front fills the whole screen. A maximized one can be that big too, under a taskbar that hides,
/// but it keeps its title bar.
fn is_covered() -> bool {
    let (mut place, mut class) = (RECT::default(), [0; 32]);
    let Some(Screen { whole, .. }) = Screen::main() else { return false };
    // SAFETY: plain queries that fill what they are given.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() || GetWindowRect(front, &mut place) == 0 {
            return false;
        }
        let len = GetClassNameW(front, class.as_mut_ptr(), class.len() as i32) as usize;
        let desktop = ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..len]).as_str());
        let titled = GetWindowLongW(front, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
        let fills = place.left <= whole.left && place.top <= whole.top && place.right >= whole.right && place.bottom >= whole.bottom;
        fills && !titled && !desktop
    }
}

unsafe extern "system" fn in_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // SAFETY: to our own thread, which is the one that this is called on.
    unsafe { PostMessageW(null_mut(), FRONT, 0, 0) };
}

/// The soft sound of Windows for "look here".
fn chime() {
    // SAFETY: plain call; it does not wait for the end of the sound.
    unsafe { MessageBeep(MB_ICONASTERISK) };
}

/// Ends a notch that runs, and waits for that.
pub fn close_running() {
    // SAFETY: plain calls; the handle is closed once.
    unsafe {
        let window = FindWindowW(CLASS, NAME);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let Some(end) = (!window.is_null()).then(|| presence::end_of(pid)).flatten() else { return };
        PostMessageW(window, WM_CLOSE, 0, 0);
        WaitForSingleObject(end, 5000);
        CloseHandle(end);
    }
}

/// Opens the drawer of a notch that runs. False if there is none.
pub fn open_running() -> bool {
    // SAFETY: plain calls.
    unsafe {
        let window = FindWindowW(CLASS, NAME);
        !window.is_null() && PostMessageW(window, AGAIN, 0, 0) != 0
    }
}

/// The places where agents can tell something. None if another notch has them.
fn pipes() -> Option<Vec<HANDLE>> {
    let name: Vec<u16> = crate::socket_path().as_os_str().encode_wide().chain([0]).collect();
    let open = |first| {
        let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: `name` ends with a zero and outlives the call.
        unsafe { CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_INBOUND | first, kind, PIPES, 0, 4096, 0, null()) }
    };
    let all: Vec<_> = (0..PIPES).map(|i| open(if i == 0 { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 })).collect();
    (all[0] != INVALID_HANDLE_VALUE).then_some(all)
}

/// Hands on to `window` what comes through this pipe. Sleeps in between.
fn receive(pipe: HANDLE, window: HWND, told: Sender<Event>) {
    loop {
        // SAFETY: the pipe is open as long as the process, and `File` must not close it.
        unsafe {
            // failing with one of these means that somebody was faster than this call
            if ConnectNamedPipe(pipe, null_mut()) == 0 && ![ERROR_PIPE_CONNECTED, ERROR_NO_DATA].contains(&GetLastError()) {
                return eprintln!("ai-notch: cannot listen: {}", std::io::Error::last_os_error());
            }
            let file = ManuallyDrop::new(File::from_raw_handle(pipe));
            for line in BufReader::new(Read::take(&*file, 1 << 20)).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
                match serde_json::from_str::<Event>(&line) {
                    Ok(event) => {
                        let _ = told.send(event);
                        PostMessageW(window, TOLD, 0, 0);
                    }
                    Err(e) => eprintln!("ai-notch: bad event ({e})"),
                }
            }
            DisconnectNamedPipe(pipe);
        }
    }
}

pub fn run() -> ExitCode {
    let Some(pipes) = pipes() else {
        eprintln!("ai-notch: it is running already");
        return ExitCode::FAILURE;
    };
    let Some(((sheet, menu), tip)) = Sheet::new(NAME, false).zip(Menu::new()).zip(Tip::new()) else {
        eprintln!("ai-notch: cannot open a window: {}", std::io::Error::last_os_error());
        return ExitCode::FAILURE;
    };
    let window = sheet.window;
    let (tell, told) = channel();
    for pipe in pipes {
        let (pipe, window, tell) = (pipe as usize, window as usize, tell.clone()); // numbers may go to another thread
        std::thread::spawn(move || receive(pipe as HANDLE, window as HWND, tell));
    }
    let (logged, logs) = channel();
    let cfg = config::load();
    let mut notch = Notch {
        sheet,
        menu,
        tip,
        store: Store::default(),
        cfg,
        icons: Vec::new(),
        layout: None,
        apps: presence::apps(),
        windows: Vec::new(),
        home: install::home().ok().and_then(|home| Folder::watch(&home, true)),
        connected: install::home().map(|home| install::agents(&home)).unwrap_or_default(),
        codex: None,
        logged,
        heard: Rc::default(),
        alive: Vec::new(),
        checking: false,
        cur: Shape::straight(rail::EMPTY),
        turn: None,
        goal: (Shape::straight(rail::EMPTY), None),
        morph: None,
        expanded: false,
        listed: false,
        shown: Vec::new(),
        active: 0,
        hover: None,
        toggled_at: (-1, -1),
        jumped: None,
        held: None,
        grip: None,
        covered: is_covered(),
        stepped: Instant::now(),
        second: 0,
        looked: Instant::now(),
        pause: LOOK.0,
        saved: cfg,
    };
    notch.follow_codex();
    notch.look_for_agents();
    notch.refresh();
    let scale = Screen::main().map_or(0.0, |s| s.scale);
    let agents = [notch.apps.iter().map(|a| a.agent).collect::<Vec<_>>(), notch.windows.iter().map(|w| w.0).collect()];
    println!("Windows {}, scale {scale}, {:?} (shown as {:?}), folders {:?}, apps {:?}, open {:?}", sheet::build(), cfg.theme, sheet::theme(&cfg), notch.connected, agents[0], agents[1]);
    // SAFETY: plain calls; the timer is closed with the process.
    unsafe {
        tell_about_full_screen(window);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(in_front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let timer = [CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, 0] // Windows 10 before 1803 knows only the other one
            .map(|kind| CreateWaitableTimerExW(null(), null(), kind, TIMER_ALL_ACCESS))
            .into_iter()
            .find(|t| !t.is_null())
            .unwrap_or(null_mut());
        listen(&mut notch, timer, &told, &logs);
    }
    ExitCode::SUCCESS
}

/// The taskbar tells its bars when an app goes to full screen, also when the same window stays in front. We are one of
/// them only for that, and take no space.
unsafe fn tell_about_full_screen(window: HWND) {
    let mut bar = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: window, uCallbackMessage: SHELL, ..Default::default() };
    // SAFETY: `bar` outlives the call.
    unsafe { SHAppBarMessage(ABM_NEW, &mut bar) };
}

/// Sleeps until something happens. The timer runs only while something moves.
unsafe fn listen(notch: &mut Notch, timer: HANDLE, told: &Receiver<Event>, logs: &Receiver<PathBuf>) {
    let (mut pace, mut moved) = (None, false);
    let mut message = MSG::default();
    // SAFETY: `timer` is a timer when anything moves, the other handles stay open while they are in `notch`, `message` is
    // ours.
    unsafe {
        let new_taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        loop {
            let wanted = notch.pace().filter(|_| !timer.is_null());
            if wanted != pace {
                match wanted {
                    Some(ms) => {
                        SetWaitableTimer(timer, &(ms as i64 * -10_000), ms, None, null(), 0);
                    }
                    None => {
                        CancelWaitableTimer(timer);
                    }
                }
                pace = wanted;
            }
            let moves = notch.moves();
            if std::mem::replace(&mut moved, moves) && !moves {
                notch.draw(); // the settled pose that a done / error flash ends on
                frames::clear();
            }
            let mut events: Vec<_> = notch.apps.iter().map(|a| a.folder.changed).chain(notch.alive.iter().map(|a| a.1)).chain(notch.home.iter().map(|h| h.changed)).collect();
            if pace.is_some() {
                events.push(timer);
            }
            let woken = MsgWaitForMultipleObjectsEx(events.len() as u32, events.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if woken == WAIT_FAILED {
                return eprintln!("ai-notch: cannot wait: {}", std::io::Error::last_os_error()); // rather than spin
            }
            match (woken - WAIT_OBJECT_0) as usize {
                at if pace.is_some() && at == events.len() - 1 => notch.step(),
                at if at < events.len() => notch.noticed(at),
                _ => {}
            }
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                match message.message {
                    WM_QUIT => return,
                    MOVED => {
                        notch.look();
                        notch.arrange();
                    }
                    FRONT => {
                        notch.look();
                        notch.look_for_agents();
                    }
                    TOLD => told.try_iter().for_each(|event| notch.ingest(event)),
                    LOGGED => {
                        logs.try_iter().for_each(|log| notch.codex.iter().for_each(|codex| codex.read_new(&log)));
                        notch.hear();
                    }
                    AGAIN => notch.expand(true),
                    // Explorer has started anew: it knows nothing of us any more
                    taskbar if taskbar == new_taskbar => {
                        tell_about_full_screen(notch.sheet.window);
                        notch.arrange();
                    }
                    _ if message.hwnd == notch.menu.sheet.window => {
                        match message.message {
                            LOST => notch.menu.put(true, false),
                            WM_MOUSEHOVER => notch.tip.say(notch.menu.tells(&message), message.pt),
                            WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_KEYDOWN | LEFT => notch.tip.hide(),
                            _ => {}
                        }
                        if let Some(wish) = notch.menu.on(&message, &notch.cfg) {
                            notch.grant(wish);
                        }
                        DispatchMessageW(&message);
                    }
                    _ => {
                        if message.hwnd == notch.sheet.window {
                            notch.on(&message);
                        }
                        DispatchMessageW(&message);
                    }
                }
                if !notch.menu.open && notch.saved != notch.cfg {
                    notch.keep();
                }
            }
        }
    }
}
