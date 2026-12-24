use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::cairo::Filter;
use gtk::glib::{self, ControlFlow};
use gtk::{gio, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::{self, Config, Position, SLIDERS, SWITCHES, Theme, Tint};
use crate::drawer::{self, MAX_ROWS, MORPH, OPEN, ease_out, headline, pick_rows};
use crate::frames;
use crate::indicator;
use crate::mascot::{self, BLEED, Scene};
use crate::paint::{self, scene_for, strip_scene};
use crate::rail::{self, EMPTY, Pair, Shape, Strip, gap, upright};
use crate::state::{Agent, Event, Op, State, Store, fmt_elapsed};

pub const APP_ID: &str = "dev.ainotch.Daemon";

/// Compact pill = a strip of agent icons; the expanded pill carries the words.
const EXPANDED: Shape = Shape::straight(OPEN);
/// ~30 frames a second are plenty for icons this small.
const FRAME: Duration = Duration::from_millis(33);
/// Our effect in KWin (see `kwin-glass`). A running KWin keeps the version it has loaded once, so one that understands
/// the notch differently needs another name.
const LENS: &str = "ai_notch_glass3";

const CSS: &str = "
window { background: transparent; }
.pill {
    background: rgba(17, 18, 22, 0.92);
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: #e6e6ea;
}
.theme-frosted { background: none; border-color: rgba(51, 52, 55, 0.64); } /* the glass is only inside of the border */
.theme-frosted .dim { color: #c8c8d0; } /* there may be something bright behind it */
/* KWin blurs, as strongly as it is set to, but GTK blurs too, in vain and at a high price for a large element: so a tiny
   one asks for it and is stretched over the whole pill, which cuts it to shape. 10px is the least GTK passes on. */
.glass { min-width: 1px; min-height: 1px; margin-bottom: -1px; }
.theme-frosted .glass { background: rgba(17, 18, 22, 0.6); backdrop-filter: blur(10px); transform: scale(800); }
/* our KWin effect draws this glass, with these corners (`kwin-glass`) */
.theme-glass { background: none; border: 1px solid transparent; border-radius: 24px; }
.theme-glass .dim { color: #e6e6ea; }
.theme-glass label { text-shadow: 0 1px rgba(0, 0, 0, 0.45); }
.bent { background: none; border: none; }
.bent .glass { background: none; backdrop-filter: none; }
.arm .glass { backdrop-filter: blur(10px); transform: scale(800); }
.pill label, .dim { font-size: 12px; }
.header { min-height: 30px; }
.list { padding: 0 14px 8px 14px; }
.row { padding: 0 6px; margin: 0 -6px; border-radius: 6px; }
.row:hover { background: rgba(255, 255, 255, 0.09); }
.dim { color: #8a8a94; }
.mono { font-family: monospace; font-size: 11px; }
.badge {
    background: rgba(245, 165, 36, 0.16);
    color: #f5a524;
    border-radius: 6px;
    padding: 0 6px;
    font-size: 11px;
}
.pill .st-needs_approval { color: #f5a524; }
.pill .st-error { color: #f05252; }
.pill .st-done { color: #3ecf8e; }
.dot { font-size: 8px; }
.icon { margin: -3px; } /* mascot::BLEED: drawn on, but not counted in the layout */
.notch-menu > contents {
    background: #17181d;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 12px;
    box-shadow: none;
    color: #e6e6ea;
}
.theme-frosted.notch-menu > contents { background: rgba(17, 18, 22, 0.6); backdrop-filter: blur(10px); }
.theme-glass.notch-menu > contents { background: none; border-color: transparent; border-radius: 24px; }
.notch-menu label { font-size: 12px; }
.notch-menu label.title { color: #8a8a94; }
.theme-frosted.notch-menu label.title, .theme-glass.notch-menu label.title { color: #c8c8d0; opacity: 1; }
.notch-menu separator { background: rgba(255, 255, 255, 0.1); }
.notch-menu modelbutton:hover, .notch-menu modelbutton:selected {
    background: rgba(255, 255, 255, 0.09);
    color: #e6e6ea;
}
/* themes hide an unticked box or fill it white (Breeze): here either would read as something else */
.notch-menu check, .notch-menu radio { color: #e6e6ea; background: none; border-color: rgba(255, 255, 255, 0.35); }
.workshop { padding: 4px 10px 6px 10px; }
.workshop .setting { min-height: 30px; }
.workshop .setting > label { min-width: 46px; }
.workshop scale { padding: 0 6px; }
.workshop scale trough { min-height: 4px; border: none; border-radius: 2px; background: rgba(255, 255, 255, 0.22); }
.workshop scale highlight { min-height: 4px; margin: 0; border: none; border-radius: 2px; background: #e6e6ea; }
.workshop scale slider { min-width: 14px; min-height: 14px; margin: -5px 0; border: none; border-radius: 7px; background: #ffffff; box-shadow: none; }
.tint { min-width: 16px; min-height: 16px; padding: 0; border: 2px solid rgba(255, 255, 255, 0.25); border-radius: 11px; box-shadow: none; }
.tint:checked { border-color: #ffffff; }
.tint.black { background: #0c0d12; }
.tint.blue { background: #1450c8; }
.tint.purple { background: #6a32c8; }
.tint.pink { background: #b82a78; }
.tint.orange { background: #b4500f; }
.tint.green { background: #14784a; }
.tint.custom { background: conic-gradient(#ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000) border-box; }
.tint.custom:checked { border-color: rgba(255, 255, 255, 0.25); } /* only open; `picked` is what a tick is for the others */
.tint.custom.picked { border-color: #ffffff; }
.palette { padding: 4px 0 6px 0; }
.workshop .palette scale { padding: 0 7px; }
.workshop .palette scale trough { min-height: 8px; border-radius: 4px; background: linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000); }
.workshop .palette scale highlight { background: none; }
.workshop .palette scale slider { margin: -3px 0; }
.reset { margin-top: 6px; padding: 0; min-height: 28px; border: none; border-radius: 8px; box-shadow: none; background: rgba(255, 255, 255, 0.12); color: #e6e6ea; }
.reset:hover { background: rgba(255, 255, 255, 0.2); }
.notch-menu slider { margin: 0; } /* Breeze's is negative, which GTK logs a warning about */
/* glass with so much of a light colour that white text would be lost on it */
.theme-glass.light, .theme-glass.light .dim, .theme-glass.light.notch-menu > contents, .theme-glass.light.notch-menu label.title,
.theme-glass.light.notch-menu modelbutton { color: #14151a; }
.theme-glass.light label { text-shadow: 0 1px rgba(255, 255, 255, 0.35); }
.theme-glass.light .badge { background: #7a4600; color: #ffffff; text-shadow: none; }
.theme-glass.light .st-needs_approval { color: #7a4600; }
.theme-glass.light .st-error { color: #a01212; }
.theme-glass.light .st-done { color: #0a5a34; }
.theme-glass.light check, .theme-glass.light radio { color: #14151a; border-color: rgba(0, 0, 0, 0.45); }
.theme-glass.light .setting trough { background: rgba(0, 0, 0, 0.25); }
.theme-glass.light .setting highlight { background: #14151a; }
.theme-glass.light .reset { background: rgba(0, 0, 0, 0.14); color: #14151a; }
";

/// The layer-shell edge for a position, and the side of the pill where its menu opens.
fn edge(p: Position) -> (Edge, gtk::PositionType) {
    match p {
        Position::Top => (Edge::Top, gtk::PositionType::Bottom),
        Position::Bottom => (Edge::Bottom, gtk::PositionType::Top),
        Position::Left => (Edge::Left, gtk::PositionType::Right),
        Position::Right => (Edge::Right, gtk::PositionType::Left),
    }
}


fn tint_in(v: &glib::Variant) -> Option<Tint> {
    v.str()?.parse().ok()
}

/// The corners of a notch that sits on the edge of the screen: those there are as round as the user wants, `near`.
fn corners(near: i32) -> String {
    let far = near.max(16);
    let line = if near > 0 { "solid" } else { "none" }; // square, it has no line along the edge
    format!(
        ".edge-top {{ border-top-style: {line}; border-radius: {near}px {near}px {far}px {far}px; }}
        .edge-right {{ border-right-style: {line}; border-radius: {far}px {near}px {near}px {far}px; }}
        .edge-bottom {{ border-bottom-style: {line}; border-radius: {far}px {far}px {near}px {near}px; }}
        .edge-left {{ border-left-style: {line}; border-radius: {near}px {far}px {far}px {near}px; }}
        .body.top {{ border-radius: {near}px {near}px 0 {far}px; }}
        .body.right {{ border-radius: {far}px 0 {near}px {near}px; }}
        .body.bottom {{ border-radius: 0 {far}px {near}px {near}px; }}
        .body.left {{ border-radius: {near}px {near}px {far}px 0; }}
        .leg.top {{ border-radius: 0 0 {near}px {far}px; }}
        .leg.right {{ border-radius: {far}px {near}px 0 0; }}
        .leg.bottom {{ border-radius: {near}px {far}px 0 0; }}
        .leg.left {{ border-radius: 0 0 {far}px {near}px; }}"
    )
}


/// Clicks on the notch, for its window. Not for the pill inside: until the mouse moves after a resize,
/// GTK places the pointer where it was in the old size, and a click there would miss a smaller pill.
fn clicks(button: u32) -> gtk::GestureClick {
    let same_window = gtk::PropagationLimit::SameNative; // the menu's own clicks are not ours
    gtk::GestureClick::builder().button(button).propagation_limit(same_window).build()
}

/// Runs `systemctl --user <verb>` on our unit without blocking the UI; true if it succeeded.
async fn systemctl(verb: &str) -> bool {
    let argv = ["systemctl", "--user", "--quiet", verb, crate::install::UNIT].map(std::ffi::OsStr::new);
    match gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE) {
        Ok(p) => p.wait_check_future().await.is_ok(),
        Err(_) => false,
    }
}

/// Calls a method of KWin or of our effect in it (see `kwin-glass`). None if there is no such thing or no answer.
async fn kwin(path: &str, interface: &str, method: &str, args: impl Fn() -> glib::Variant) -> Option<glib::Variant> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    bus.call_future(Some("org.kde.KWin"), path, interface, method, Some(&args()), None, gio::DBusCallFlags::NONE, 2000).await.ok()
}

async fn effects(method: &str) -> bool {
    kwin("/Effects", "org.kde.kwin.Effects", method, || (LENS,).to_variant()).await.is_some_and(|a| a.get() == Some((true,)))
}

/// The menu's choice between `all` values of a setting: does what `pick` does with one, and remembers it.
fn choice<T: Copy>(name: &str, all: &'static [T], key: fn(T) -> &'static str, now: T, pick: impl Fn(T) + 'static) -> gio::ActionEntry<gtk::ApplicationWindow> {
    let saved_as = name.to_string();
    gio::ActionEntry::builder(&name.replace('_', "-"))
        .parameter_type(Some(glib::VariantTy::STRING))
        .state(key(now).to_variant())
        .activate(move |_, action, picked| {
            let picked = picked.and_then(|v| v.str());
            if let Some(&value) = all.iter().find(|v| Some(key(**v)) == picked) {
                action.set_state(&key(value).to_variant());
                pick(value);
                config::save(&saved_as, format!("{:?}", key(value)));
            }
        })
        .build()
}

/// The desktop's own soft "look here" sound, as loud as its notifications are set to be.
fn chime() {
    let argv = ["canberra-gtk-play", "--id=message-highlight"].map(std::ffi::OsStr::new);
    if let Err(e) = gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE) {
        eprintln!("ai-notch: cannot play a sound with canberra-gtk-play (package libcanberra): {e}");
    }
}

/// Where the pointer is on the screen, told its place in a window that moved from `before` to `since`, `age` milliseconds
/// before that. In the same one, it is where it is more `likely` to be; not knowing that (NaN), the window has moved.
fn on_screen((x, y): Pair, before: Pair, since: Pair, age: i32, likely: Pair) -> Pair {
    let [old, new] = [before, since].map(|o| (o.0 + x, o.1 + y));
    let off = |p: Pair| (p.0 - likely.0).hypot(p.1 - likely.1);
    if age < 0 || age == 0 && off(old) < off(new) { old } else { new }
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

    let app = gtk::Application::builder().application_id(APP_ID).build();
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
        return; // opened again while it runs: see below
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
    window.set_namespace(Some("dock")); // what panels call themselves: KWin hides everything else to show the desktop
    window.set_exclusive_zone(0);
    window.set_keyboard_mode(KeyboardMode::None);

    let notch = Notch::new(window.clone(), cfg);
    window.set_child(Some(&notch.layers));
    if let Err(e) = listen(notch.clone()) {
        eprintln!("ai-notch: cannot listen on {}: {e}", crate::socket_path().display());
        app.quit();
        return;
    }
    let sink = notch.clone();
    if let Some(w) = crate::codex_watch::start(move |ev| sink.ingest(ev)) {
        let _ = notch.codex.set(w);
    }
    let sink = notch.clone();
    std::mem::forget(crate::presence::start(move |agent, open| sink.set_open(agent, open)));
    window.present();
    notch.render();
    let me = notch.clone();
    window.surface().expect("it is shown").connect_enter_monitor(move |_, _| me.arrange());
    let me = notch.clone();
    window.frame_clock().expect("it is shown").connect_after_paint(move |_| me.moved());
    app.connect_activate(move |_| notch.expand(true));
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_css_classes(classes);
    l
}

/// One line of the drawer. Events fill it in anew but never replace it, so a click right after one still finds it.
struct Row {
    line: gtk::Box,
    icon: gtk::DrawingArea,
    name: gtk::Label,
    status: gtk::Label,
    elapsed: gtk::Label,
    /// What the icon draws, like `Notch::top`.
    top: Rc<Cell<(Op, Agent, Instant)>>,
}

impl Row {
    fn new() -> Self {
        let name = label("", &[]);
        name.set_xalign(0.0);
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let status = label("", &[]);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_max_width_chars(20);
        let elapsed = label("", &["dim", "mono"]);
        elapsed.set_width_chars(6);
        elapsed.set_xalign(1.0);
        let top = Rc::new(Cell::new((Op::Idle, Agent::Custom, Instant::now())));
        let icon = top_icon(26, 18, &top); // one width for all, so the names line up

        let line = gtk::Box::builder().spacing(8).css_classes(["row"]).accessible_role(gtk::AccessibleRole::Button).build();
        line.set_cursor_from_name(Some("pointer"));
        line.append(&icon);
        line.append(&name);
        line.append(&status);
        line.append(&elapsed);
        Row { line, icon, name, status, elapsed, top }
    }
}

struct Notch {
    cfg: Cell<Config>,
    menu: gtk::PopoverMenu,
    store: RefCell<Store>,
    window: gtk::ApplicationWindow,
    /// `back`, `pill` and `strip`, one over the other.
    layers: gtk::Overlay,
    /// The background of a notch that is bent around a corner: `bend` draws it, on two boxes that ask KWin for the blur.
    back: gtk::Fixed,
    bend: gtk::DrawingArea,
    arms: [gtk::Box; 2],
    /// The background of a straight one, and the drawer in it.
    pill: gtk::Box,
    icon: gtk::DrawingArea,
    indicator: gtk::DrawingArea,
    title: gtk::Label,
    badge: gtk::Label,
    done_dot: gtk::Label,
    header: gtk::Box,
    strip: gtk::Fixed,
    /// What the strip shows: the icons with their widths, and how high they are. Going clockwise around the screen.
    icons: RefCell<Vec<(gtk::Widget, f64)>>,
    icon_size: Cell<f64>,
    codex: OnceCell<Rc<crate::codex_watch::Watcher>>,
    /// agents whose desktop app is running (from `presence`)
    open: RefCell<Vec<Agent>>,
    /// pids that already have an exit watch
    exit_watched: RefCell<HashSet<u32>>,
    list: gtk::Box,
    rows: Vec<Row>,
    /// The sessions the rows show now, from the top.
    shown: RefCell<Vec<String>>,
    /// Below the rows: how many more there are, or that there are none.
    note: gtk::Label,
    live_icons: RefCell<Vec<gtk::DrawingArea>>,
    /// What the header draws: top session's operation, agent and state-entry time.
    top: Rc<Cell<(Op, Agent, Instant)>>,
    anim: Cell<bool>,
    resize: RefCell<Option<gtk::TickCallbackId>>,
    /// The notch's outline now (mid-morph included), and which icon is in the corner if it is bent around one.
    cur: Cell<Shape>,
    turn: Cell<Option<f64>>,
    /// The same for what it is heading to.
    goal: Cell<(Shape, Option<f64>)>,
    expanded: Cell<bool>,
    /// Where on the notch the pointer holds it, once that is known, and whether it is being dragged.
    held: Cell<Option<(f64, f64)>>,
    dragging: Cell<bool>,
    /// How far along the rim of the screen its middle is from the pointer that drags it, and from there to the rim.
    grip: Cell<Option<(f64, Pair)>>,
    /// The size of the screen without its panels, once measured.
    area: Cell<Option<Pair>>,
    /// The sizes asked for the window during a drag, and where on the screen it gets to with each.
    asked: RefCell<Vec<((i32, i32), Pair)>>,
    /// Where the window was on the screen before the last frame that moved it, and since that; with the time of that frame.
    seen: Cell<(Pair, Pair, i64)>,
    /// The pointer that drags it: its place on the screen, how far it goes in a millisecond, and when that was.
    pointer: Cell<(Pair, Pair, u32)>,
    /// Whether KWin has our glass effect.
    lens: Cell<bool>,
    /// The style of its corners, see `corners`.
    shape: gtk::CssProvider,
    /// In the menu's page "Customize": what is only for the glass, only for the other themes, and what it says when our effect is missing.
    /// They come and go inside of the page. A page that goes itself comes back empty, or GTK crashes.
    tuning: gtk::Box,
    edging: gtk::Box,
    missing: gtk::Label,
    /// Where the pointer was when a click opened or closed the drawer.
    toggled_at: Cell<(f64, f64)>,
    /// The session whose row was clicked last, and whether its window was found.
    jump: RefCell<(String, Option<bool>)>,
    stale_timer: Cell<bool>,
}

/// `agent` returns which mascot to draw and its scene; `dot`: optional status dot.
fn icon_area(width: i32, size: i32, dot: Option<State>, agent: impl Fn() -> (Agent, Scene) + 'static) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.add_css_class("icon");
    a.set_content_width(width + 2 * BLEED);
    a.set_content_height(size + 2 * BLEED);
    a.set_halign(gtk::Align::Center); // an upright strip is as wide as its widest icon
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |area, on, _, _| {
        // As a picture: GTK repaints all of the notch in every frame, also the icons that hold still, and would go through
        // the drawing of them again.
        let scale = area.native().and_then(|n| n.surface()).map_or(1.0, |s| s.scale());
        let (agent, scene) = agent();
        let Some(mut picture) = frames::picture(agent, scene, (width, size), scale) else { return };
        if let Some(st) = dot {
            let Some(dotted) = paint::dotted(&picture, (width, size), scale, st) else { return };
            picture = dotted;
        }
        let _ = on.set_source_surface(&picture, 0.0, 0.0);
        on.source().set_filter(Filter::Nearest); // pixel for pixel, also where a scaled screen puts it between two of them
        let _ = on.paint();
    });
    a
}

/// The icon of the session that `top` tells about.
fn top_icon(width: i32, size: i32, top: &Rc<Cell<(Op, Agent, Instant)>>) -> gtk::DrawingArea {
    let top = top.clone();
    icon_area(width, size, None, move || {
        let (op, agent, since) = top.get();
        (agent, scene_for(op, since))
    })
}



impl Notch {
    fn new(window: gtk::ApplicationWindow, cfg: Config) -> Rc<Self> {
        let top = Rc::new(Cell::new((Op::Idle, Agent::Custom, Instant::now())));
        let icon = top_icon(20, 20, &top);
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
        let done_dot = label("●", &["st-done", "dot"]);
        done_dot.set_valign(gtk::Align::Center);
        done_dot.set_visible(false);
        header.append(&done_dot);

        header.set_visible(false); // compact pill shows the strip instead
        let strip = gtk::Fixed::new();

        let list = gtk::Box::new(gtk::Orientation::Vertical, 3);
        list.add_css_class("list");
        list.set_visible(false);
        let rows: Vec<_> = std::iter::repeat_with(Row::new).take(MAX_ROWS).collect();
        rows.iter().for_each(|r| list.append(&r.line));
        let note = label("", &["dim"]);
        list.append(&note);

        let pill = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pill.add_css_class("pill");
        pill.set_overflow(gtk::Overflow::Hidden);
        pill.append(&gtk::Box::builder().css_classes(["glass"]).halign(gtk::Align::Center).can_target(false).build());
        pill.append(&header);
        pill.append(&list);
        let shape = gtk::CssProvider::new();
        shape.load_from_string(&corners(cfg.corners.clamp(0, 24)));
        gtk::style_context_add_provider_for_display(&WidgetExt::display(&window), &shape, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        let (back, bend) = (gtk::Fixed::new(), gtk::DrawingArea::new());
        back.set_can_target(false);
        let arms = [(); 2].map(|_| {
            let arm = gtk::Box::builder().overflow(gtk::Overflow::Hidden).build();
            arm.append(&gtk::Box::builder().css_classes(["glass"]).halign(gtk::Align::Center).hexpand(true).build());
            back.put(&arm, 0.0, 0.0);
            arm
        });
        back.put(&bend, 0.0, 0.0);
        let layers = gtk::Overlay::builder().child(&back).build();
        layers.add_overlay(&pill);
        layers.add_overlay(&strip);

        let menu = gtk::PopoverMenu::from_model(None::<&gio::Menu>);
        menu.set_has_arrow(false);
        menu.set_parent(&window);

        let notch = Rc::new(Notch {
            cfg: Cell::new(cfg),
            menu,
            store: RefCell::default(),
            window,
            layers,
            back,
            bend,
            arms,
            pill,
            icon,
            indicator,
            title,
            badge,
            done_dot,
            header,
            strip,
            icons: RefCell::default(),
            icon_size: Cell::default(),
            codex: OnceCell::new(),
            open: RefCell::default(),
            exit_watched: RefCell::default(),
            list,
            rows,
            shown: RefCell::default(),
            note,
            live_icons: RefCell::default(),
            top,
            anim: Cell::new(false),
            resize: RefCell::default(),
            cur: Cell::new(Shape::straight(EMPTY)),
            turn: Cell::default(),
            goal: Cell::new((Shape::straight(EMPTY), None)),
            expanded: Cell::new(false),
            held: Cell::default(),
            dragging: Cell::new(false),
            grip: Cell::default(),
            area: Cell::default(),
            asked: RefCell::default(),
            seen: Cell::default(),
            pointer: Cell::default(),
            lens: Cell::new(false),
            shape,
            tuning: gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build(),
            edging: gtk::Box::new(gtk::Orientation::Vertical, 0),
            missing: gtk::Label::builder().label("Glass needs its add-on for KWin, see the README. Until then it is frosted.").wrap(true).max_width_chars(20).xalign(0.0).visible(false).build(),
            toggled_at: Cell::default(),
            jump: RefCell::default(),
            stale_timer: Cell::new(false),
        });
        let me = notch.clone();
        notch.bend.set_draw_func(move |_, cr, w, h| {
            paint::bent(cr, (w as f64, h as f64), me.corner(), me.cur.get().tidy(), me.near() as f64, me.theme() == Theme::Dark);
        });
        let click = clicks(gtk::gdk::BUTTON_PRIMARY);
        let me = notch.clone();
        click.connect_released(move |_, _, x, y| match me.row_at(x, y) {
            Some(row) => me.jump(row),
            // the second half of a double click on a row: the first is closing the drawer
            None if me.jump.borrow().1 == Some(true) && me.resize.borrow().is_some() => {}
            None => {
                me.toggled_at.set((x, y));
                me.list.set_can_target(false);
                me.expand(!me.expanded.get());
            }
        });
        notch.window.add_controller(click);
        let motion = gtk::EventControllerMotion::new();
        let me = notch.clone();
        motion.connect_motion(move |_, x, y| me.list.set_can_target((x, y) != me.toggled_at.get())); // see `row_at`
        notch.window.add_controller(motion);
        let drag = gtk::GestureDrag::new();
        let me = notch.clone();
        drag.connect_drag_begin(move |_, _, _| {
            me.held.set(None);
            me.grip.set(None);
        });
        let me = notch.clone();
        drag.connect_drag_update(move |drag, _, _| me.drag(drag));
        let me = notch.clone();
        drag.connect_drag_end(move |_, _, _| {
            if me.dragging.take() {
                let (position, offset) = me.rest().let_go(me.area.get(), me.expanded.get().then_some(OPEN));
                me.cfg.update(|cfg| Config { position, offset, ..cfg });
                config::save("position", format!("{:?}", position.key()));
                config::save("offset", offset);
                me.retarget(); // no icon stays halfway around a corner
            }
        });
        notch.window.add_controller(drag);
        let jumped = gio::SimpleAction::new("jumped", Some(glib::VariantTy::BOOLEAN));
        let me = notch.clone();
        jumped.connect_activate(move |_, found| me.jumped(found.and_then(|v| v.get()) == Some(true)));
        notch.window.application().expect("the window has its application").add_action(&jumped);
        notch.place();
        if cfg.theme == Theme::Glass {
            notch.grind();
        }
        notch.fill_menu();
        notch
    }

    /// Puts the notch in its place, and gives it its looks.
    fn place(&self) {
        self.window.set_layer(if self.cfg.get().over_fullscreen { Layer::Overlay } else { Layer::Top });
        self.arrange();
    }

    /// The theme it can show: without our effect in KWin, glass is frosted.
    fn theme(&self) -> Theme {
        match self.cfg.get().theme {
            Theme::Glass if !self.lens.get() => Theme::Frosted,
            theme => theme,
        }
    }

    /// Only KWin can bend what is behind the notch: has it load our effect for the glass theme, and drop it after.
    fn grind(self: &Rc<Self>) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let method = if me.cfg.get().theme == Theme::Glass { "loadEffect" } else { "unloadEffect" };
            let _ = effects(method).await; // false also when it is loaded already
            me.lens.set(effects("isEffectLoaded").await);
            me.place();
            let tunable = me.lens.get() && me.clone().tune().await;
            me.tuning.set_visible(tunable);
            me.edging.set_visible(me.theme() != Theme::Glass);
            me.missing.set_visible(!tunable && me.cfg.get().theme == Theme::Glass);
        });
    }

    /// Gives the glass the user's looks; false if our effect in KWin is missing, or too old for that.
    async fn tune(self: Rc<Self>) -> bool {
        // reads them when it is sent: the calls for several quick changes may overtake each other until then
        let look = || {
            let cfg = self.cfg.get();
            let [bend, blur, shine, tint] = [cfg.glass_bend, cfg.glass_blur, cfg.glass_shine, cfg.glass_tint].map(|v| v.clamp(0, 100) as u32);
            (bend, blur, shine, tint, cfg.glass_color.0, cfg.glass_corners.clamp(0, 24) as u32).to_variant()
        };
        kwin("/AiNotchGlass", "dev.ainotch.Glass", "look", look).await.is_some()
    }
    /// To pick any other colour for the glass: a button that shows it, and what that opens. There, a field has the colours
    /// of one hue, from pale to full and from dark to bright, above a slider for the hue.
    fn palette(self: &Rc<Self>, color: &gio::SimpleAction) -> (gtk::ToggleButton, gtk::Box) {
        let now = |color: &gio::SimpleAction| color.state().as_ref().and_then(tint_in).unwrap_or(Tint(0));
        let hsv = Rc::new(Cell::new(now(color).to_hsv())); // not only the colour: black and grey would forget the hue
        let field = gtk::DrawingArea::builder().content_height(96).build();
        field.update_property(&[gtk::accessible::Property::Label("Color")]);
        let hue = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
        hue.set_round_digits(-1);
        hue.update_property(&[gtk::accessible::Property::Label("Hue")]);
        hue.set_value(hsv.get().0 as f64);
        let palette = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["palette"]).visible(false).build();
        palette.append(&field);
        palette.append(&hue);
        let shown = gtk::DrawingArea::builder().content_width(10).content_height(10).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        let other = gtk::ToggleButton::builder().css_classes(["tint", "custom"]).tooltip_text("any other").valign(gtk::Align::Center).child(&shown).build();

        let at = hsv.clone();
        field.set_draw_func(move |_, cr, w, h| {
            let ((hue, s, v), w, h) = (at.get(), w as f64, h as f64);
            for (x, y, turn) in [(w - 8.0, 8.0, 3.0), (w - 8.0, h - 8.0, 0.0), (8.0, h - 8.0, 1.0), (8.0, 8.0, 2.0)] {
                cr.arc(x, y, 8.0, turn * std::f64::consts::FRAC_PI_2, (turn + 1.0) * std::f64::consts::FRAC_PI_2);
            }
            cr.clip();
            let (r, g, b) = config::hsv_to_rgb((hue, 1.0, 1.0));
            cr.set_source_rgb(r as f64, g as f64, b as f64);
            let _ = cr.paint();
            for ((x, y), (from, to), c) in [((w, 0.0), (1.0, 0.0), 1.0), ((0.0, h), (0.0, 1.0), 0.0)] {
                let shade = gtk::cairo::LinearGradient::new(0.0, 0.0, x, y);
                shade.add_color_stop_rgba(0.0, c, c, c, from);
                shade.add_color_stop_rgba(1.0, c, c, c, to);
                let _ = cr.set_source(&shade);
                let _ = cr.paint();
            }
            let (x, y) = ((s as f64 * w).clamp(8.0, w - 8.0), ((1.0 - v as f64) * h).clamp(8.0, h - 8.0));
            for (r, c) in [(7.0, 0.0), (5.5, 1.0)] {
                cr.arc(x, y, r, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(c, c, c, 0.4 + 0.6 * c);
                cr.set_line_width(2.0);
                let _ = cr.stroke();
            }
        });
        let of = color.clone();
        shown.set_draw_func(move |_, cr, w, h| {
            let Tint(c) = Some(now(&of)).filter(|c| c.name().is_none()).unwrap_or(Tint(0xffffff));
            let part = |at: u32| (c >> at & 255) as f64 / 255.0;
            cr.arc(w as f64 / 2.0, h as f64 / 2.0, w as f64 / 2.0, 0.0, std::f64::consts::TAU);
            cr.set_source_rgb(part(16), part(8), part(0));
            let _ = cr.fill();
        });

        let (at, action) = (hsv.clone(), color.clone());
        let pick = move |h: f32, s: f32, v: f32| {
            at.set((h, s, v));
            action.activate(Some(&Tint::from_hsv(at.get()).to_string().to_variant()));
        };
        let drag = gtk::GestureDrag::new();
        let (at, to, area) = (hsv.clone(), pick.clone(), field.clone());
        let point = move |x: f64, y: f64| {
            let part = |v: f64, whole: i32| (v / whole.max(1) as f64).clamp(0.0, 1.0) as f32;
            to(at.get().0, part(x, area.width()), 1.0 - part(y, area.height()));
        };
        let start = point.clone();
        drag.connect_drag_begin(move |_, x, y| start(x, y));
        drag.connect_drag_update(move |drag, dx, dy| {
            if let Some((x, y)) = drag.start_point() {
                point(x + dx, y + dy);
            }
        });
        field.add_controller(drag);
        let at = hsv.clone();
        // only by hand, unlike a change of the value: that also comes with another colour from elsewhere
        hue.connect_change_value(move |_, _, value| {
            let (_, s, v) = at.get();
            pick(value.clamp(0.0, 1.0) as f32, s, v);
            glib::Propagation::Proceed
        });
        let (button, area) = (other.clone(), field.clone());
        let follow = move |color: &gio::SimpleAction| {
            let tint = now(color);
            if Tint::from_hsv(hsv.get()) != tint {
                hsv.set(tint.to_hsv());
                hue.set_value(hsv.get().0 as f64);
            }
            if tint.name().is_none() { button.add_css_class("picked") } else { button.remove_css_class("picked") }
            shown.queue_draw();
            area.queue_draw();
        };
        follow(color);
        color.connect_state_notify(follow);

        let (menu, below) = (self.menu.downgrade(), palette.clone());
        other.connect_toggled(move |other| {
            below.set_visible(other.is_active());
            if let Some(menu) = menu.upgrade().filter(|m| m.is_mapped()) {
                menu.queue_resize(); // see `fill_menu`
                menu.present();
            }
        });
        let button = other.clone();
        self.menu.connect_closed(move |_| button.set_active(false));
        (other, palette)
    }

    /// The page "Customize" in the menu. It shows every change at once, on the notch and on the menu itself.
    fn workshop(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["workshop"]).build();
        page.append(&self.tuning);
        page.append(&self.missing);
        page.append(&self.edging);
        let setting = |within: &gtk::Box, name, widget: &gtk::Widget| {
            let row = gtk::Box::builder().spacing(10).css_classes(["setting"]).build();
            row.append(&gtk::Label::builder().label(name).xalign(0.0).build());
            row.append(widget);
            within.append(&row);
        };
        let scales = SLIDERS.map(|(name, key, highest, value)| {
            let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, highest, 1.0);
            scale.set_hexpand(true);
            scale.update_property(&[gtk::accessible::Property::Label(name)]);
            scale.set_value(*value(&mut self.cfg.get()) as f64);
            let me = self.clone();
            scale.connect_value_changed(move |scale| {
                let mut cfg = me.cfg.get();
                *value(&mut cfg) = scale.value() as i32;
                me.cfg.set(cfg);
                if key == "corners" {
                    me.shape.load_from_string(&corners(me.near()));
                    me.bend.queue_draw();
                } else {
                    me.dress();
                    glib::spawn_future_local(me.clone().tune());
                }
            });
            scale
        });
        let (of_others, of_glass) = scales.split_last().expect("there are sliders");
        for (scale, (name, ..)) in of_glass.iter().zip(SLIDERS) {
            setting(&self.tuning, name, scale.upcast_ref());
        }
        let (me, tint) = (self.clone(), scales[4].clone());
        let color = gio::SimpleAction::new_stateful("glass-color", Some(glib::VariantTy::STRING), &self.cfg.get().glass_color.to_string().to_variant());
        color.connect_activate(move |color, picked| {
            let Some(picked) = picked.and_then(tint_in) else { return };
            color.set_state(&picked.to_string().to_variant());
            me.cfg.update(|cfg| Config { glass_color: picked, ..cfg });
            if tint.value() == 0.0 {
                tint.set_value(50.0); // without any tint, its colour would not show
            }
            me.dress();
            glib::spawn_future_local(me.clone().tune());
        });
        self.window.add_action(&color);
        let colors = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        for (name, _) in Tint::ALL {
            let dot = gtk::ToggleButton::builder().css_classes(["tint", name]).tooltip_text(name).valign(gtk::Align::Center).build();
            dot.set_detailed_action_name(&format!("win.glass-color::{name}"));
            colors.append(&dot);
        }
        let (other, palette) = self.palette(&color);
        colors.append(&other);
        setting(&self.tuning, "Color", colors.upcast_ref());
        self.tuning.append(&palette);
        setting(&self.edging, "Corners", of_others.upcast_ref());
        let reset = gtk::Button::builder().label("Reset").css_classes(["reset"]).build();
        let me = self.clone();
        reset.connect_clicked(move |_| {
            let mut new = Config::default();
            if me.tuning.is_visible() {
                let _ = WidgetExt::activate_action(&me.window, "win.glass-color", Some(&new.glass_color.to_string().to_variant()));
            }
            // only what is seen on the page
            for ((.., value), scale) in SLIDERS.iter().zip(&scales).filter(|(_, scale)| scale.is_visible()) {
                scale.set_value(*value(&mut new) as f64);
            }
        });
        page.append(&reset);
        page
    }

    /// What is behind the icons and the text.
    fn dress(&self) {
        let theme = format!("theme-{}", self.theme().key());
        let edge = format!("edge-{}", self.cfg.get().position.key());
        let shape = match () {
            _ if self.cur.get().tidy().bent() => "bent",
            _ if self.theme() == Theme::Glass => "round",
            _ => &edge,
        };
        let text = if self.cfg.get().is_light() { "light" } else { "" };
        self.pill.set_css_classes(&["pill", &theme, shape, text]);
        self.menu.set_css_classes(&["background", "menu", "notch-menu", &theme, text]); // the first two are GTK's
    }

    /// Its icons and its place.
    fn rest(&self) -> Strip {
        let Config { position: on, offset, margin, .. } = self.cfg.get();
        let widths = self.icons.borrow().iter().map(|(_, w)| *w).collect();
        Strip { widths, size: self.icon_size.get(), on, offset, margin: margin as f64 }
    }

    /// The corner it is bent around, or would be if dragged on.
    fn corner(&self) -> Position {
        self.rest().corner().0
    }

    /// How round its corners at the edge of the screen are.
    fn near(&self) -> i32 {
        self.cfg.get().corners.clamp(0, 24)
    }

    /// Between the notch and its edge of the screen; bent, or at the end of its edge, also to the other edge there.
    fn margin(&self) -> i32 {
        self.cfg.get().margin
    }

    /// The outline for its state and place, and which icon is in the corner if that is close.
    fn wanted(&self) -> (Shape, Option<f64>) {
        if self.expanded.get() { (EXPANDED, None) } else { self.rest().wanted(self.dragging.get()) }
    }

    /// The edges the window is anchored to, each with its margin. In the middle of an edge the compositor keeps it there;
    /// anywhere else the window is also anchored to the end that is nearer. Never to both ends: that would stretch the
    /// window, and clicks beside the notch have to reach the windows underneath.
    fn berth(&self) -> [(Edge, Option<i32>); 4] {
        let Config { position, offset, .. } = self.cfg.get();
        let margin = self.margin();
        let bent = self.turn.get().is_some() || self.cur.get().tidy().bent();
        let near = match offset {
            0 => None,
            _ if bent => Some(margin),
            _ => {
                let (w, h) = self.cur.get().tidy().body;
                Some(gap(offset, if upright(position) { h } else { w }, self.side() as f64, margin as f64))
            }
        };
        let start = if upright(position) { Edge::Top } else { Edge::Left };
        let end = if upright(position) { Edge::Bottom } else { Edge::Right };
        let on = edge(position).0;
        [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left].map(|e| {
            let at = if e == on { Some(margin) } else { near.filter(|_| e == if offset > 0 { start } else { end }) };
            (e, at)
        })
    }

    /// Puts everything where it belongs for the outline the notch has now: the window, what is in it, where it takes clicks.
    fn arrange(&self) {
        let (shape, turn) = (self.cur.get().tidy(), self.turn.get());
        let Config { position, .. } = self.cfg.get();
        let (corner, rest) = (self.corner(), self.rest());
        let (right, bottom, bent) = (rail::is_right(corner), rail::is_bottom(corner), shape.bent());
        // all the way around the corner the window keeps one size, big enough for both ends of that
        let (mut w, mut h) = shape.bounds();
        if turn.is_some() {
            let (flat, tall) = (rest.compact(Position::Top), rest.compact(Position::Left));
            (w, h) = (w.max(flat.0), h.max(tall.1));
        }
        let size = (w as i32, h as i32);
        for (edge, margin) in self.berth() {
            self.window.set_anchor(edge, margin.is_some());
            self.window.set_margin(edge, margin.unwrap_or(0));
        }
        if let Some(area) = self.area.get().filter(|_| self.dragging.get()) {
            self.asked.borrow_mut().push((size, self.origin(area, size)));
        }
        self.back.set_size_request(size.0, size.1);
        self.window.set_default_size(size.0, size.1); // lets the layer surface shrink, not just grow

        let align = |far, whole: bool| if whole { gtk::Align::Fill } else if far { gtk::Align::End } else { gtk::Align::Start };
        self.pill.set_halign(align(right, shape.body.0 == w));
        self.pill.set_valign(align(bottom, shape.body.1 == h));
        self.pill.set_size_request(shape.body.0 as i32, shape.body.1 as i32);
        self.dress();

        // from distances to the corner to places in the window
        let area = |(wide, high): Pair, down: f64| {
            let x = if right { w - wide } else { 0.0 };
            (x as i32, if bottom { h - high - down } else { down } as i32, wide as i32, high as i32)
        };
        let (body, leg) = (area(shape.body, 0.0), area(shape.leg, 0.0));
        let drawn = bent && self.theme() != Theme::Glass;
        self.bend.set_visible(drawn);
        self.bend.set_size_request(size.0, size.1);
        self.bend.queue_draw();
        let below = area((shape.leg.0, (shape.leg.1 - shape.body.1).max(0.0)), shape.body.1);
        for ((arm, part), (x, y, w, h)) in self.arms.iter().zip(["body", "leg"]).zip([body, below]) {
            arm.set_visible(drawn && self.theme() == Theme::Frosted);
            arm.set_css_classes(&["arm", part, corner.key()]);
            arm.set_size_request(w, h);
            self.back.move_(arm, x as f64, y as f64);
        }

        // also what tells our effect in KWin the outline
        if let Some(surface) = self.window.surface() {
            let rect = |(x, y, w, h)| gtk::cairo::RectangleInt::new(x, y, w, h);
            let region = gtk::cairo::Region::create_rectangle(&rect(body));
            if bent {
                let _ = region.union_rectangle(&rect(leg));
            }
            surface.set_input_region((bent || shape.body != (w, h)).then_some(&region));
        }

        let side = edge(position).1;
        if bent {
            // the menu opens inside of the bend
            let (x, wide) = if right { (body.0, body.2 - leg.2) } else { (leg.2, body.2 - leg.2) };
            self.menu.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x, body.1, wide.max(1), body.3)));
            self.menu.set_halign(if right { gtk::Align::End } else { gtk::Align::Start });
            self.menu.set_position(if bottom { gtk::PositionType::Top } else { gtk::PositionType::Bottom });
        } else {
            self.menu.set_pointing_to(None);
            self.menu.set_halign(gtk::Align::Fill);
            self.menu.set_position(side);
        }

        let icons = self.icons.borrow();
        let align = if turn.is_some() { gtk::Align::Fill } else { gtk::Align::Center };
        self.strip.set_halign(align);
        self.strip.set_valign(align);
        if icons.is_empty() {
            return;
        }
        // a straight strip has a widget of its own size, in the middle of the notch
        let (within, (left, top)) = match turn {
            Some(_) => ((w, h), (0.0, 0.0)),
            None => (rest.compact(position), if upright(position) { (3.0, rail::END) } else { (rail::END, 3.0) }),
        };
        for ((icon, wide), (x, y)) in icons.iter().zip(rest.icons(turn, within)) {
            self.strip.move_(icon, (x - wide / 2.0 - left).round(), (y - self.icon_size.get() / 2.0 - top).round());
        }
    }

    /// The screen the notch is on, once the compositor has put it there.
    fn screen(&self) -> Option<gtk::gdk::Monitor> {
        WidgetExt::display(&self.window).monitor_at_surface(&self.window.surface()?)
    }

    /// The length of the screen's side with the notch. Before it is on a screen: of the smallest, so it is sure to show up.
    fn side(&self) -> i32 {
        let upright = upright(self.cfg.get().position);
        let length = |m: gtk::gdk::Monitor| if upright { m.geometry().height() } else { m.geometry().width() };
        let all = WidgetExt::display(&self.window).monitors();
        self.screen().map(length).or_else(|| all.iter().flatten().map(length).min()).unwrap_or(0)
    }

    /// Finds out how much of the screen the panels at its edges leave. Only a window along all of an edge gets to know.
    fn measure(self: &Rc<Self>) {
        self.area.set(None);
        let found = Rc::new(Cell::new((0.0, 0.0)));
        for upright in [false, true] {
            let ruler = gtk::Window::builder().default_width(1).default_height(1).build();
            ruler.init_layer_shell();
            ruler.set_layer(Layer::Background);
            ruler.set_monitor(self.screen().as_ref());
            let ends = if upright { [Edge::Top, Edge::Bottom] } else { [Edge::Left, Edge::Right] };
            ends.into_iter().for_each(|e| ruler.set_anchor(e, true));
            ruler.present();
            let (me, found) = (self.clone(), found.clone());
            ruler.surface().expect("it is shown").connect_layout(move |_, w, h| {
                found.update(|(all_w, all_h)| if upright { (all_w, h as f64) } else { (w as f64, all_h) });
                if found.get().0 > 0.0 && found.get().1 > 0.0 {
                    me.area.set(Some(found.get()));
                }
                let ruler = ruler.clone();
                glib::idle_add_local_once(move || ruler.destroy());
            });
        }
    }

    /// Where the top left corner of a window of this size is on a screen with this `area`.
    fn origin(&self, area: Pair, (w, h): (i32, i32)) -> Pair {
        let [top, right, bottom, left] = self.berth().map(|(_, margin)| margin.map(|m| m as f64));
        let at = |start: Option<f64>, end: Option<f64>, all: f64, len: f64| match (start, end) {
            (Some(start), _) => start,
            (_, Some(end)) => all - len - end,
            _ => (all - len) / 2.0,
        };
        (at(left, right, area.0, w as f64), at(top, bottom, area.1, h as f64))
    }

    /// Where along the rim of the screen the middle of the notch is seen.
    fn along(&self, area: Pair) -> f64 {
        self.rest().along(area, self.expanded.get().then_some(OPEN))
    }

    /// After a frame: remembers where that put the window. With a new size that is only once the compositor has agreed to it.
    fn moved(&self) {
        let (size, mut asked) = ((self.window.width(), self.window.height()), self.asked.borrow_mut());
        let Some(i) = asked.iter().rposition(|(s, _)| *s == size) else { return };
        asked.drain(..i);
        let (now, (_, last, _)) = (asked[0].1, self.seen.get());
        if now != last {
            self.seen.set((last, now, glib::monotonic_time()));
        }
    }

    /// Moves the notch along the rim of the screen with the pointer that holds it, around the corners too.
    fn drag(self: &Rc<Self>, drag: &gtk::GestureDrag) {
        // no time: that is GTK repeating the last position, as it does when something on the notch changes
        let Some((x, y)) = drag.point(None).filter(|_| drag.current_event_time() != 0) else { return };
        // only the first move tells where it is held: for the click, GTK may go by the size it had before (see `clicks`)
        let Some((x0, y0)) = self.held.get() else {
            self.held.set(Some((x, y)));
            return self.measure();
        };
        if !self.dragging.get() {
            if !self.window.drag_check_threshold(x0 as i32, y0 as i32, x as i32, y as i32) {
                return;
            }
            self.dragging.set(true);
            drag.set_state(gtk::EventSequenceState::Claimed); // so it is not a click
            // While frames keep coming, GTK tells the latest place of the pointer once in each. In between, it would be told
            // before the compositor has moved the notch, and count twice: that shakes.
            let me = self.clone();
            self.window.add_tick_callback(move |_, _| if me.dragging.get() { ControlFlow::Continue } else { ControlFlow::Break });
        }
        let Some(area) = self.area.get() else { return };
        let (grip, to_rim) = self.grip.get().unwrap_or_else(|| {
            let origin = self.origin(area, (self.window.width(), self.window.height()));
            let (x, y) = (origin.0 + x0, origin.1 + y0);
            self.asked.borrow_mut().clear();
            self.seen.set((origin, origin, 0));
            self.pointer.set(((x, y), (f64::NAN, f64::NAN), 0)); // no speed yet
            let to_rim = match self.cfg.get().position {
                _ if self.cur.get().tidy().bent() => (0.0, 0.0),
                Position::Top => (0.0, -y),
                Position::Right => (area.0 - x, 0.0),
                Position::Bottom => (0.0, area.1 - y),
                Position::Left => (-x, 0.0),
            };
            (self.along(area) - rail::nearest((x + to_rim.0, y + to_rim.1), area), to_rim)
        });
        self.grip.set(Some((grip, to_rim)));
        // the pointer's place is told relative to where the window was at that time
        let (before, since, moved) = self.seen.get();
        let (time, (last, speed, then)) = (drag.current_event_time(), self.pointer.get());
        let passed = time.wrapping_sub(then) as f64;
        let likely = (last.0 + speed.0 * passed, last.1 + speed.1 * passed);
        let age = time.wrapping_sub((moved / 1000) as u32) as i32; // both are milliseconds since the start of the computer
        let (x, y) = on_screen((x, y), before, since, age, likely);
        let speed = if then != 0 && passed > 0.0 { ((x - last.0) / passed, (y - last.1) / passed) } else { speed };
        self.pointer.set(((x, y), speed, time));
        let (position, offset) = rail::place(rail::nearest((x + to_rim.0, y + to_rim.1), area) + grip, area);
        if position != self.cfg.get().position
            && let Some(action) = self.window.lookup_action("position").and_downcast::<gio::SimpleAction>()
        {
            action.set_state(&position.key().to_variant());
        }
        self.cfg.update(|cfg| Config { position, offset, ..cfg });
        self.retarget();
    }

    /// The right-click menu: screen edge, theme, the switches, start at login, quit.
    fn fill_menu(self: &Rc<Self>) {
        let me = self.clone();
        let position = choice("position", &Position::ALL, Position::key, self.cfg.get().position, move |p| {
            me.cfg.update(|cfg| Config { position: p, offset: 0, ..cfg });
            me.render();
            config::save("offset", 0);
        });
        let me = self.clone();
        let theme = choice("theme", &Theme::ALL, Theme::key, self.cfg.get().theme, move |t| {
            me.cfg.update(|cfg| Config { theme: t, ..cfg });
            me.place();
            me.grind();
        });
        let quit = gio::ActionEntry::builder("quit")
            // a clean exit, which the unit's Restart=on-failure leaves alone
            .activate(|w: &gtk::ApplicationWindow, _, _| w.application().expect("app window").quit())
            .build();
        self.window.add_action_entries([position, theme, quit]);

        let login = gio::SimpleAction::new_stateful("start-at-login", None, &false.to_variant());
        login.connect_activate(|action, _| {
            let action = action.clone();
            glib::spawn_future_local(async move {
                // ask systemd, not the tick: that is only as fresh as the last time the menu opened
                let verb = if systemctl("is-enabled").await { "disable" } else { "enable" };
                if !systemctl(verb).await {
                    eprintln!("ai-notch: systemd could not change start at login (is the service installed?)");
                }
                action.set_state(&systemctl("is-enabled").await.to_variant());
            });
        });
        self.window.add_action(&login);

        let edges = gio::Menu::new();
        for (name, p) in ["Top", "Bottom", "Left", "Right"].into_iter().zip(Position::ALL) {
            edges.append(Some(name), Some(&format!("win.position::{}", p.key())));
        }
        let themes = gio::Menu::new();
        for (name, t) in ["Dark", "Frosted Glass", "Glass"].into_iter().zip(Theme::ALL) {
            themes.append(Some(name), Some(&format!("win.theme::{}", t.key())));
        }
        let (page, slot) = (gio::Menu::new(), gio::MenuItem::new(None, None));
        slot.set_attribute_value("custom", Some(&"customize".to_variant()));
        page.append_item(&slot);
        themes.append_submenu(Some("Customize"), &page);
        let switches = gio::Menu::new();
        for (name, key, saved, value) in SWITCHES {
            let switch = gio::SimpleAction::new_stateful(&key.replace('_', "-"), None, &value(&mut self.cfg.get()).to_variant());
            let me = self.clone();
            switch.connect_activate(move |switch, _| {
                let mut cfg = me.cfg.get();
                let on = !*value(&mut cfg);
                *value(&mut cfg) = on;
                me.cfg.set(cfg);
                switch.set_state(&on.to_variant());
                me.place();
                me.render();
                config::save(key, saved[on as usize]);
                if key == "sound" && on {
                    chime(); // that's the one
                }
            });
            self.window.add_action(&switch);
            switches.append(Some(name), Some(&format!("win.{}", switch.name())));
        }
        let app = gio::Menu::new();
        app.append(Some("Start at Login"), Some("win.start-at-login"));
        app.append(Some("Quit"), Some("win.quit"));
        let model = gio::Menu::new();
        model.append_section(Some("Screen Edge"), &edges);
        model.append_section(Some("Theme"), &themes);
        model.append_section(None, &switches);
        model.append_section(None, &app);
        self.menu.set_menu_model(Some(&model));
        self.menu.add_child(&self.workshop(), "customize");
        // each page as high as it needs to be: GTK measures that, but leaves the open menu as it is
        let mut inside = self.menu.first_child();
        while let Some(widget) = inside {
            if let Some(scroller) = widget.downcast_ref::<gtk::ScrolledWindow>() {
                scroller.set_policy(gtk::PolicyType::External, gtk::PolicyType::External); // never shows a scroll bar
            }
            if let Some(pages) = widget.downcast_ref::<gtk::Stack>() {
                pages.set_interpolate_size(false);
                let menu = self.menu.downgrade();
                pages.connect_visible_child_notify(move |_| {
                    if let Some(menu) = menu.upgrade().filter(|m| m.is_mapped()) {
                        menu.queue_resize();
                        menu.present();
                    }
                });
                break;
            }
            inside = widget.first_child();
        }

        let (me, saved) = (self.clone(), Cell::new(self.cfg.get()));
        self.menu.connect_closed(move |_| {
            // not while a slider moves: that would write the file many times a second
            let (mut old, mut new) = (saved.replace(me.cfg.get()), me.cfg.get());
            for (_, key, _, value) in SLIDERS {
                if value(&mut old) != value(&mut new) {
                    config::save(key, *value(&mut new));
                }
            }
            if old.glass_color != new.glass_color {
                config::save("glass_color", format!("\"{}\"", new.glass_color));
            }
        });

        let click = clicks(gtk::gdk::BUTTON_SECONDARY);
        let menu = self.menu.clone();
        click.connect_pressed(move |_, _, _, _| {
            menu.popup();
            let login = login.clone(); // it may have been changed outside the notch
            glib::spawn_future_local(async move { login.set_state(&systemctl("is-enabled").await.to_variant()) });
        });
        self.window.add_controller(click);
    }

    /// The drawer's row at a place in the window. None for a pointer that has not moved since it opened the drawer: GTK
    /// does not know yet where on the drawer that is, and the click is meant to close it again.
    fn row_at(&self, x: f64, y: f64) -> Option<usize> {
        let hit = self.window.pick(x, y, gtk::PickFlags::NON_TARGETABLE).filter(|_| (x, y) != self.toggled_at.get())?;
        self.rows.iter().position(|r| hit == r.line || hit.is_ancestor(&r.line))
    }

    /// Opens or closes the drawer. Closing it means the finished sessions were seen.
    fn expand(self: &Rc<Self>, open: bool) {
        self.expanded.set(open);
        if open {
            self.jump.take();
        } else {
            self.store.borrow_mut().acknowledge();
        }
        self.render();
    }

    /// Brings the window of the session in a row to the front; `jumped` hears how that went.
    fn jump(self: &Rc<Self>, row: usize) {
        let Some(s) = self.shown.borrow().get(row).and_then(|id| self.store.borrow().sessions.get(id).cloned()) else { return };
        self.jump.replace((s.session_id.clone(), None));
        let me = self.clone();
        glib::spawn_future_local(async move {
            match crate::jump::to(&s).await {
                Ok(()) => glib::timeout_future_seconds(1).await, // plenty: the answer takes milliseconds
                Err(e) => eprintln!("ai-notch: cannot ask KWin for a window: {e}"),
            }
            if me.jump.borrow().1.is_none() {
                me.jumped(false);
            }
        });
    }

    fn jumped(self: &Rc<Self>, found: bool) {
        self.jump.borrow_mut().1 = Some(found);
        if found {
            self.expand(false);
        } else {
            self.render();
        }
    }

    /// Morphs the pill toward the size its state calls for, starting from wherever it is now,
    /// so a click (or state change) mid-animation reverses smoothly.
    fn retarget(self: &Rc<Self>) {
        let expanded = self.expanded.get();
        self.header.set_visible(expanded);
        self.strip.set_visible(!expanded);
        let (shape, turn) = self.wanted();
        let goal = (shape, turn.filter(|_| shape.bent() || self.turn.get().is_some())); // straight, it only ends a turn
        let running = self.resize.borrow().is_some();
        if goal == self.goal.replace(goal) && (running || !self.dragging.get()) {
            return self.arrange(); // the icons may be others
        }
        if !expanded {
            self.list.set_visible(false);
        }
        if let Some(id) = self.resize.take() {
            id.remove();
        }
        let arrive = move |me: &Self| {
            me.cur.set(goal.0);
            me.turn.set(goal.1.filter(|_| goal.0.bent() || me.dragging.get()));
            me.goal.set((goal.0, me.turn.get()));
            me.arrange();
            me.list.set_visible(goal.0 == EXPANDED);
        };
        // With no frames while hidden it jumps, so it reappears at the right size. Dragged, it follows the pointer.
        if !self.window.is_visible() || self.dragging.get() {
            return arrive(self);
        }
        // let go halfway around a corner, it turns on; else the outline changes with the icons in their places already
        let (from, turning) = (self.cur.get(), self.turn.get().zip(goal.1));
        self.turn.set(goal.1);
        let start = Cell::new(None::<i64>);
        let me = self.clone();
        let id = self.window.add_tick_callback(move |_, clock| {
            let now = clock.frame_time();
            let t0 = start.get().unwrap_or(now);
            start.set(Some(t0));
            let t = (now - t0) as f64 / MORPH.as_micros() as f64;
            if t >= 1.0 {
                me.resize.take(); // done: drop our own id so nothing ticks while idle
                arrive(&me);
                return ControlFlow::Break;
            }
            if let Some((from, to)) = turning {
                let turn = from + (to - from) * ease_out(t);
                me.turn.set(Some(turn));
                me.cur.set(me.rest().bend(turn).shape);
            } else {
                me.cur.set(from.to(goal.0, ease_out(t)));
            }
            me.arrange();
            ControlFlow::Continue
        });
        self.resize.replace(Some(id));
    }

    fn ingest(self: &Rc<Self>, ev: Event) {
        // Codex's hook tells about every question, also those that its own reviewer answers
        let asks = ev.agent == Agent::Codex && ev.state == State::NeedsApproval;
        if asks && self.codex.get().is_some_and(|codex| !codex.asks_user(&ev.session_id)) {
            return;
        }
        let pid = ev.pid;
        let asks = self.store.borrow_mut().apply(ev, Instant::now());
        if asks && self.cfg.get().sound {
            chime();
        }
        if let Some(pid) = pid.filter(|p| self.exit_watched.borrow_mut().insert(*p)) {
            let me = self.clone();
            let watching = crate::presence::watch_exit(pid, move || {
                me.exit_watched.borrow_mut().remove(&pid);
                if me.store.borrow_mut().remove_pid(pid) {
                    me.render();
                }
            });
            if !watching {
                self.exit_watched.borrow_mut().remove(&pid);
                self.store.borrow_mut().remove_pid(pid); // already gone
            }
        }
        self.render();
    }

    fn set_open(self: &Rc<Self>, agent: Agent, open: bool) {
        let mut v = self.open.borrow_mut();
        let was = v.contains(&agent);
        if was != open {
            if open {
                v.push(agent);
            } else {
                v.retain(|a| *a != agent);
            }
            drop(v);
            self.render();
        }
    }

    /// Safety net for sessions without a pid that never sent an end event; runs only while some
    /// session is running, then removes itself. (Sessions with a pid end via `watch_exit`.)
    fn ensure_stale_timer(self: &Rc<Self>) {
        if self.stale_timer.get() || !self.store.borrow().any_running() {
            return;
        }
        self.stale_timer.set(true);
        let me = self.clone();
        glib::timeout_add_seconds_local(60, move || {
            if me.store.borrow_mut().expire_stale(Instant::now()) {
                me.render();
            }
            if me.store.borrow().any_running() {
                return ControlFlow::Continue;
            }
            me.stale_timer.set(false);
            ControlFlow::Break
        });
    }

    /// Redraws the icons, only while some session animates; the timer removes itself after. It is not a tick callback:
    /// that wakes up for every frame of the screen, on a fast one ten times for each time there is something to draw.
    fn ensure_anim(self: &Rc<Self>) {
        if self.anim.get() || !self.store.borrow().animating(Instant::now()) {
            return;
        }
        self.anim.set(true);
        let (origin, last_sec) = (Instant::now(), Cell::new(u64::MAX));
        let me = self.clone();
        glib::timeout_add_local(FRAME, move || {
            frames::step();
            me.indicator.queue_draw();
            me.icon.queue_draw();
            me.live_icons.borrow().iter().for_each(|i| i.queue_draw());
            let now = Instant::now();
            let store = me.store.borrow();
            // Elapsed labels only need a refresh when the shown second changes.
            let sec = now.duration_since(origin).as_secs();
            if sec != last_sec.replace(sec) && me.list.is_visible() {
                for (id, row) in me.shown.borrow().iter().zip(&me.rows) {
                    if let Some(s) = store.sessions.get(id) {
                        row.elapsed.set_text(&fmt_elapsed(s.elapsed(now)));
                    }
                }
            }
            if store.animating(now) {
                return ControlFlow::Continue;
            }
            frames::clear();
            // SAFETY: only gives back what is free. Without it, the space of the many small pictures would stay with the notch.
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0) };
            me.anim.set(false); // the frame asked for above is the settled pose that a done / error flash ends on
            ControlFlow::Break
        });
    }

    fn render(self: &Rc<Self>) {
        let now = Instant::now();
        let show;
        {
            let store = self.store.borrow();
            let ranked = store.ranked();
            let active: Vec<_> = ranked.iter().copied().filter(|s| s.state != State::Idle).collect();

            match ranked.first() {
                None => self.top.set((Op::Idle, Agent::Custom, now)),
                Some(s) => self.top.set((s.state.op(s.tool_name.as_deref()), s.agent, s.since)),
            }
            let head = headline(&ranked);
            self.title.set_text(&head.title);
            self.badge.set_text(head.badge.as_deref().unwrap_or_default());
            self.badge.set_visible(head.badge.is_some());
            self.done_dot.set_visible(head.done);
            self.icon.set_visible(!ranked.is_empty());
            self.indicator.set_visible(!active.is_empty());
            self.icon.queue_draw();
            self.indicator.queue_draw();

            let mut live_icons = self.live_icons.borrow_mut();
            live_icons.clear();

            while let Some(c) = self.strip.first_child() {
                self.strip.remove(&c);
            }
            let mut strip = self.icons.borrow_mut();
            strip.clear();
            let open = self.open.borrow();
            let icons = store.strip(|a| open.contains(&a));
            if icons.is_empty() {
                self.strip.put(&label("No agents", &["dim"]), 0.0, 0.0);
            }
            let cfg = self.cfg.get();
            let size = if cfg.large_icons { 40 } else { 30 };
            self.icon_size.set(size as f64);
            for i in &icons {
                let (agent, live, status, since) = (i.agent, i.live, i.status, i.since);
                let scene = strip_scene(live, status, since);
                // the alert mascot already jumps and shows "!", so no amber dot on top of it
                let dot = i.status.filter(|_| scene != Scene::Alert);
                // sprite icons are wider than tall: give them a wider slot so they are not shrunk
                let width = if mascot::wide(agent) { size * 3 / 2 } else { size };
                let area = icon_area(width, size, dot, move || (agent, strip_scene(live, status, since)));
                area.set_tooltip_text(Some(agent.label()));
                if scene != Scene::Sleep {
                    live_icons.push(area.clone());
                }
                self.strip.put(&area, 0.0, 0.0);
                strip.push((area.upcast(), width as f64));
            }
            let count = active.len();
            let mut shown = self.shown.borrow_mut();
            if !self.expanded.get() {
                shown.clear(); // nobody sees the rows: most urgent first
            }
            let listed = pick_rows(active, &shown);
            *shown = listed.iter().map(|s| s.session_id.clone()).collect();
            for (i, row) in self.rows.iter().enumerate() {
                row.line.set_visible(i < listed.len());
            }
            for (row, s) in self.rows.iter().zip(&listed) {
                row.name.set_text(s.folder().unwrap_or(s.agent.label()));
                row.name.set_tooltip_text(Some(s.agent.label()));
                if *self.jump.borrow() == (s.session_id.clone(), Some(false)) {
                    row.status.set_text(drawer::LOST);
                    row.status.set_css_classes(&[]);
                } else {
                    row.status.set_text(&drawer::status(s));
                    row.status.set_css_classes(&["dim", &format!("st-{}", s.state.css())]);
                }
                row.elapsed.set_text(&fmt_elapsed(s.elapsed(now)));
                let op = s.state.op(s.tool_name.as_deref());
                row.top.set((op, s.agent, s.since));
                row.icon.queue_draw();
                if scene_for(op, s.since) != Scene::Sleep {
                    live_icons.push(row.icon.clone());
                }
            }
            let note = drawer::note(count, listed.len());
            self.note.set_visible(note.is_some());
            if let Some((text, middle)) = note {
                self.note.set_text(&text);
                self.note.set_xalign(if middle { 0.5 } else { 0.0 });
            }
            show = !cfg.hide_when_idle || self.expanded.get() || !listed.is_empty() || !icons.is_empty();
        }
        self.window.set_visible(show);
        self.retarget();
        self.ensure_anim();
        self.ensure_stale_timer();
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
    fn it_knows_where_the_pointer_is_while_the_window_moves() {
        let at = |age, likely| on_screen((25.0, 50.0), (0.0, 477.0), (0.0, 496.0), age, (25.0, likely)).1;
        assert_eq!((at(9, 0.0), at(-9, 999.0)), (546.0, 527.0), "after the window has moved, and before");
        assert_eq!((at(0, 550.0), at(0, 530.0)), (546.0, 527.0), "in the same moment, as fast as it was");
        assert_eq!(at(0, f64::NAN), 546.0, "at the start of a drag");
    }


}