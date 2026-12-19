use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Instant;

use gtk::glib::{self, ControlFlow};
use gtk::{gio, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::{self, Config, LayerChoice};
use crate::indicator;
use crate::state::{Agent, Event, Op, State, Store, fmt_elapsed};

/// Pill sizes: sleek when idle, wide enough for "Claude · Bash +2" when active.
const IDLE: (f64, f64) = (150.0, 32.0);
const ACTIVE: (f64, f64) = (240.0, 32.0);
const EXPANDED: (f64, f64) = (340.0, 120.0);
const ANIM_US: f64 = 320_000.0;
const MAX_ROWS: usize = 4;
const FRAME_US: i64 = 33_000;

const CSS: &str = "
window { background: transparent; }
.pill {
    background: rgba(17, 18, 22, 0.92);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-top: none;
    border-radius: 0 0 16px 16px;
    color: #e6e6ea;
}
.pill label { font-size: 12px; }
.header { min-height: 30px; }
.list { padding: 0 14px 8px 14px; }
.dim { color: #8a8a94; }
.mono { font-family: monospace; font-size: 11px; }
.badge {
    background: rgba(245, 165, 36, 0.16);
    color: #f5a524;
    border-radius: 6px;
    padding: 0 6px;
    font-size: 11px;
}
.st-needs_approval { color: #f5a524; }
.st-error { color: #f05252; }
.st-done { color: #3ecf8e; }
";

fn target_size(expanded: bool, active: bool) -> (f64, f64) {
    match (expanded, active) {
        (true, _) => EXPANDED,
        (false, true) => ACTIVE,
        (false, false) => IDLE,
    }
}

/// Ease-out cubic interpolation between two sizes; `t` is clamped to 0..=1.
fn lerp_size(from: (f64, f64), to: (f64, f64), t: f64) -> (i32, i32) {
    let e = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    (
        (from.0 + (to.0 - from.0) * e).round() as i32,
        (from.1 + (to.1 - from.1) * e).round() as i32,
    )
}

pub fn run() -> ExitCode {
    // A tiny pill doesn't need the GPU renderer, which maps ~100 MB of Mesa/Vulkan.
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: still single-threaded; GTK has not started yet.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    if let Err(e) = gtk::init() {
        eprintln!("ai-notch: failed to initialize GTK: {e}");
        return ExitCode::FAILURE;
    }
    if !gtk4_layer_shell::is_supported() {
        eprintln!(
            "ai-notch: zwlr_layer_shell_v1 is not available.\n\
             Run under a Wayland compositor that supports it (KDE Plasma 6 / KWin), \
             and make sure GDK_BACKEND is not forcing x11."
        );
        return ExitCode::FAILURE;
    }

    let app = gtk::Application::builder().application_id("dev.ainotch.Daemon").build();
    app.connect_activate(build_ui);
    // shortcut: SIGINT/SIGTERM skip this, leaving a stale socket that the next start removes.
    app.connect_shutdown(|_| {
        let _ = std::fs::remove_file(crate::socket_path());
    });
    // GTK must not parse our clap args.
    if app.run_with_args::<&str>(&[]) == gtk::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_ui(app: &gtk::Application) {
    if !app.windows().is_empty() {
        return; // a second `ai-notch daemon` just re-activates this one
    }
    let cfg = config::load();
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("no display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.set_resizable(false);
    window.init_layer_shell();
    window.set_namespace(Some("ai-notch"));
    window.set_layer(match cfg.layer {
        LayerChoice::Top => Layer::Top,
        LayerChoice::Overlay => Layer::Overlay,
    });
    window.set_anchor(Edge::Top, true); // only Top: compositor centers it horizontally
    window.set_margin(Edge::Top, cfg.top_margin);
    window.set_exclusive_zone(0);
    window.set_keyboard_mode(KeyboardMode::None);

    let notch = Notch::new(window.clone(), cfg);
    window.set_child(Some(&notch.pill));
    if let Err(e) = listen(notch.clone()) {
        eprintln!("ai-notch: cannot listen on {}: {e}", crate::socket_path().display());
        app.quit();
        return;
    }
    let sink = notch.clone();
    if let Some(w) = crate::codex_watch::start(move |ev| sink.ingest(ev)) {
        std::mem::forget(w); // lives for the whole process, like the window
    }
    window.present();
    notch.render();
}

fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return false };
    // SAFETY: signal 0 only checks existence/permission, it sends nothing.
    pid > 0
        && (unsafe { libc::kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_css_classes(classes);
    l
}

struct Notch {
    cfg: Config,
    store: RefCell<Store>,
    window: gtk::ApplicationWindow,
    pill: gtk::Box,
    icon: gtk::DrawingArea,
    indicator: gtk::DrawingArea,
    title: gtk::Label,
    badge: gtk::Label,
    list: gtk::Box,
    /// (session_id, elapsed label) for the drawer rows currently shown.
    elapsed_labels: RefCell<Vec<(String, gtk::Label)>>,
    /// What the header draws: top session's operation, agent and state-entry time.
    top: Rc<Cell<(Op, Agent, Instant)>>,
    anim: RefCell<Option<gtk::TickCallbackId>>,
    resize: RefCell<Option<gtk::TickCallbackId>>,
    /// Current pill size (mid-morph included) and the size it is heading to.
    cur: Cell<(f64, f64)>,
    goal: Cell<(f64, f64)>,
    expanded: Cell<bool>,
    pid_timer: Cell<bool>,
}

fn icon_area(size: i32, agent: impl Fn() -> Agent + 'static) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, cr, w, h| indicator::draw_icon(cr, w as f64, h as f64, agent()));
    a
}

impl Notch {
    fn new(window: gtk::ApplicationWindow, cfg: Config) -> Rc<Self> {
        let top = Rc::new(Cell::new((Op::Idle, Agent::Custom, Instant::now())));
        let icon = {
            let top = top.clone();
            icon_area(16, move || top.get().1)
        };
        let indicator = gtk::DrawingArea::new();
        indicator.set_content_width(22);
        indicator.set_content_height(16);
        indicator.set_valign(gtk::Align::Center);
        {
            let top = top.clone();
            indicator.set_draw_func(move |area, cr, w, h| {
                let (op, agent, since) = top.get();
                let t = area.frame_clock().map_or(0, |c| c.frame_time()) as f64 / 1e6;
                indicator::draw_op(cr, w as f64, h as f64, op, agent, t, since.elapsed().as_secs_f64());
            });
        }
        let title = gtk::Label::new(None);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_max_width_chars(24);
        let badge = label("", &["badge"]);
        badge.set_valign(gtk::Align::Center);
        badge.set_visible(false);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        header.add_css_class("header");
        header.set_halign(gtk::Align::Center);
        header.append(&icon);
        header.append(&title);
        header.append(&badge);
        header.append(&indicator);

        let list = gtk::Box::new(gtk::Orientation::Vertical, 3);
        list.add_css_class("list");
        list.set_visible(false);

        let pill = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pill.add_css_class("pill");
        pill.set_overflow(gtk::Overflow::Hidden);
        pill.append(&header);
        pill.append(&list);
        let (w, h) = lerp_size(IDLE, IDLE, 1.0);
        pill.set_size_request(w, h);
        window.set_default_size(w, h);

        let notch = Rc::new(Notch {
            cfg,
            store: RefCell::default(),
            window,
            pill,
            icon,
            indicator,
            title,
            badge,
            list,
            elapsed_labels: RefCell::default(),
            top,
            anim: RefCell::default(),
            resize: RefCell::default(),
            cur: Cell::new(IDLE),
            goal: Cell::new(IDLE),
            expanded: Cell::new(false),
            pid_timer: Cell::new(false),
        });
        let click = gtk::GestureClick::new();
        let me = notch.clone();
        click.connect_released(move |_, _, _, _| {
            me.expanded.set(!me.expanded.get());
            me.retarget();
        });
        notch.pill.add_controller(click);
        notch
    }

    /// Morphs the pill toward the size its state calls for, starting from wherever it is now,
    /// so a click (or state change) mid-animation reverses smoothly.
    fn retarget(self: &Rc<Self>) {
        let to = target_size(self.expanded.get(), self.store.borrow().any_active());
        if to == self.goal.get() {
            return;
        }
        self.goal.set(to);
        if to != EXPANDED {
            self.list.set_visible(false);
        }
        if let Some(id) = self.resize.take() {
            id.remove();
        }
        let from = self.cur.get();
        if !self.window.is_visible() {
            // No frames while hidden: jump, so it reappears at the right size.
            let (w, h) = lerp_size(from, to, 1.0);
            self.cur.set(to);
            self.pill.set_size_request(w, h);
            self.window.set_default_size(w, h);
            return;
        }
        let start = Cell::new(None::<i64>);
        let me = self.clone();
        let id = self.pill.add_tick_callback(move |pill, clock| {
            let now = clock.frame_time();
            let t0 = start.get().unwrap_or(now);
            start.set(Some(t0));
            let t = ((now - t0) as f64 / ANIM_US).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            me.cur.set((from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e));
            let (w, h) = lerp_size(from, to, t);
            pill.set_size_request(w, h);
            me.window.set_default_size(w, h); // lets the layer surface shrink, not just grow
            if t < 1.0 {
                return ControlFlow::Continue;
            }
            me.list.set_visible(to == EXPANDED);
            me.resize.take(); // done: drop our own id so nothing ticks while idle
            ControlFlow::Break
        });
        self.resize.replace(Some(id));
    }

    fn ingest(self: &Rc<Self>, ev: Event) {
        let done = (ev.state == State::Done).then(|| ev.session_id.clone());
        let seq = self.store.borrow_mut().apply(ev, Instant::now());
        if let Some(id) = done {
            let me = self.clone();
            glib::timeout_add_seconds_local_once(5, move || {
                if me.store.borrow_mut().expire_done(&id, seq) {
                    me.render();
                }
            });
        }
        self.render();
    }

    /// Liveness checks run only while some session is non-idle, then the timer removes itself.
    fn ensure_pid_timer(self: &Rc<Self>) {
        if self.pid_timer.get() || !self.store.borrow().any_active() {
            return;
        }
        self.pid_timer.set(true);
        let me = self.clone();
        glib::timeout_add_seconds_local(5, move || {
            let mut store = me.store.borrow_mut();
            let pruned = store.prune(pid_alive);
            let staled = store.expire_stale(Instant::now());
            drop(store);
            if pruned || staled {
                me.render();
            }
            if me.store.borrow().any_active() {
                return ControlFlow::Continue;
            }
            me.pid_timer.set(false);
            ControlFlow::Break
        });
    }

    /// Per-frame redraws run only while some session animates; the tick removes itself after.
    fn ensure_anim(self: &Rc<Self>) {
        if self.anim.borrow().is_some() || !self.store.borrow().animating(Instant::now()) {
            return;
        }
        let (origin, last_sec, last_draw) = (Instant::now(), Cell::new(u64::MAX), Cell::new(0));
        let me = self.clone();
        let id = self.indicator.add_tick_callback(move |area, clock| {
            // ~30 fps is plenty for a 22px indicator and halves+ the cost on high-refresh screens.
            if clock.frame_time() - last_draw.get() >= FRAME_US {
                last_draw.set(clock.frame_time());
                area.queue_draw();
            }
            let now = Instant::now();
            let store = me.store.borrow();
            // Elapsed labels only need a refresh when the shown second changes.
            let sec = now.duration_since(origin).as_secs();
            if sec != last_sec.replace(sec) && me.list.is_visible() {
                for (id, l) in me.elapsed_labels.borrow().iter() {
                    if let Some(s) = store.sessions.get(id) {
                        l.set_text(&fmt_elapsed(s.elapsed(now)));
                    }
                }
            }
            if store.animating(now) {
                return ControlFlow::Continue;
            }
            me.anim.take();
            ControlFlow::Break
        });
        self.anim.replace(Some(id));
    }

    fn render(self: &Rc<Self>) {
        let now = Instant::now();
        let show;
        {
            let store = self.store.borrow();
            let ranked = store.ranked();
            let active: Vec<_> = ranked.iter().filter(|s| s.state != State::Idle).collect();

            match ranked.first() {
                None => {
                    self.top.set((Op::Idle, Agent::Custom, now));
                    self.title.set_text("No agents");
                    self.badge.set_visible(false);
                }
                Some(s) => {
                    self.top.set((s.state.op(s.tool_name.as_deref()), s.agent, s.since));
                    let approval = s.state == State::NeedsApproval;
                    self.badge.set_text(s.tool_name.as_deref().unwrap_or("approve"));
                    self.badge.set_visible(approval);
                    let what = match (&s.tool_name, s.state) {
                        _ if approval => String::new(),
                        (Some(t), State::ToolRunning) => format!(" · {t}"),
                        _ => format!(" · {}", s.state.label()),
                    };
                    let more = if active.len() > 1 { format!(" +{}", active.len() - 1) } else { String::new() };
                    self.title.set_text(&format!("{}{what}{more}", s.agent.label()));
                }
            }
            self.icon.set_visible(!ranked.is_empty());
            self.indicator.set_visible(!active.is_empty());
            self.icon.queue_draw();
            self.indicator.queue_draw();

            while let Some(c) = self.list.first_child() {
                self.list.remove(&c);
            }
            let mut elapsed_labels = self.elapsed_labels.borrow_mut();
            elapsed_labels.clear();
            if active.is_empty() {
                self.list.append(&label("No active sessions", &["dim"]));
            }
            for s in active.iter().take(MAX_ROWS) {
                let folder = s.cwd.as_deref().and_then(|c| c.rsplit('/').find(|p| !p.is_empty()));
                let name = label(folder.unwrap_or(s.agent.label()), &[]);
                name.set_tooltip_text(Some(s.agent.label()));
                name.set_xalign(0.0);
                name.set_hexpand(true);
                name.set_ellipsize(gtk::pango::EllipsizeMode::End);
                let status = match &s.tool_name {
                    Some(t) if s.state.is_working() => format!("{} · {t}", s.state.label()),
                    _ => s.state.label().to_string(),
                };
                let status = label(&status, &["dim", &format!("st-{}", s.state.css())]);
                status.set_ellipsize(gtk::pango::EllipsizeMode::End);
                status.set_max_width_chars(20);
                let elapsed = label(&fmt_elapsed(s.elapsed(now)), &["dim", "mono"]);
                elapsed.set_width_chars(6);
                elapsed.set_xalign(1.0);

                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let agent = s.agent;
                row.append(&icon_area(13, move || agent)); // static: drawn once, never ticks
                row.append(&name);
                row.append(&status);
                row.append(&elapsed);
                self.list.append(&row);
                elapsed_labels.push((s.session_id.clone(), elapsed));
            }
            if active.len() > MAX_ROWS {
                let more = label(&format!("+{} more", active.len() - MAX_ROWS), &["dim"]);
                more.set_xalign(0.0);
                self.list.append(&more);
            }
            show = !self.cfg.hide_when_idle || !active.is_empty();
        }
        if !show {
            self.expanded.set(false); // reappear as the compact pill
        }
        self.window.set_visible(show);
        self.retarget();
        self.ensure_anim();
        self.ensure_pid_timer();
    }
}

/// Accepts connections on the main loop via gio async I/O: no threads, never blocks the UI.
fn listen(notch: Rc<Notch>) -> Result<(), glib::Error> {
    let path = crate::socket_path();
    let _ = std::fs::remove_file(&path); // stale socket from a crashed run
    let listener = gio::SocketListener::new();
    listener.add_address(
        &gio::UnixSocketAddress::new(&path),
        gio::SocketType::Stream,
        gio::SocketProtocol::Default,
        None::<&glib::Object>,
    )?;
    glib::spawn_future_local(async move {
        loop {
            let conn = match listener.accept_future().await {
                Ok((conn, _)) => conn,
                Err(e) => {
                    // Bail instead of spinning on a persistent error (e.g. EMFILE).
                    // Exit rather than live on deaf: systemd's Restart=on-failure brings us back.
                    eprintln!("ai-notch: socket accept failed, exiting so systemd restarts: {e}");
                    std::process::exit(1);
                }
            };
            let notch = notch.clone();
            glib::spawn_future_local(async move {
                let input = gio::DataInputStream::new(&conn.input_stream());
                // shortcut: line length is unbounded; fine for a same-user 0700 runtime dir.
                while let Ok(Some(line)) = input.read_line_utf8_future(glib::Priority::DEFAULT).await {
                    if line.trim().is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Event>(&line) {
                        Ok(ev) => notch.ingest(ev),
                        Err(e) => {
                            let head: String = line.chars().take(200).collect();
                            let more = if head.len() < line.len() { format!("… ({} bytes)", line.len()) } else { String::new() };
                            eprintln!("ai-notch: bad event ({e}): {head}{more}");
                        }
                    }
                }
                drop(conn); // keep the connection open until its stream is drained
            });
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_hits_endpoints_and_clamps() {
        assert_eq!(lerp_size(IDLE, EXPANDED, 0.0), (150, 32));
        assert_eq!(lerp_size(IDLE, EXPANDED, 1.0), (340, 120));
        assert_eq!(lerp_size(IDLE, EXPANDED, 2.0), (340, 120));
        assert_eq!(lerp_size(EXPANDED, IDLE, -1.0), (340, 120));
        let (w, _) = lerp_size(IDLE, EXPANDED, 0.5);
        assert!(w > 250, "ease-out should be past the midpoint at t=0.5, got {w}");
    }

    #[test]
    fn target_sizes() {
        assert_eq!(target_size(false, false), IDLE);
        assert_eq!(target_size(false, true), ACTIVE);
        assert_eq!(target_size(true, false), EXPANDED);
        assert_eq!(target_size(true, true), EXPANDED);
    }
}
