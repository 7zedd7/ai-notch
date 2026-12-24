//! What the notch and its menu are made of on Windows: a window without a toolkit that cairo fills, what is behind it for
//! the glass, and text in the font of Windows.
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use cairo::{Context, Format, ImageSurface};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::{ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::PCWSTR;
use windows_sys::w;

use crate::config::{Config, Theme};
use crate::indicator;
use crate::lens::{Body, Glass};
use crate::mascot::rrect;
use crate::rail::Pair;

pub const CLASS: PCWSTR = w!("ai-notch");
/// The screen is another one now, or its scale or taskbar.
pub const MOVED: u32 = WM_APP;
/// The taskbar tells something (see `APPBARDATA`).
pub const SHELL: u32 = WM_APP + 2;
/// Another window is in front, or an app has gone to full screen or back.
pub const FRONT: u32 = WM_APP + 3;
/// Another window than this one has the keyboard now.
pub const LEFT: u32 = WM_APP + 4;
/// Windows needs its picture again.
pub const LOST: u32 = WM_APP + 6;
/// The mouse button that held something on this window is up, or somebody else has taken the mouse.
pub const DROPPED: u32 = WM_APP + 5;

/// Pixels that both cairo and Windows can use.
pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pub surface: Option<ImageSurface>,
    pub size: (i32, i32),
}

impl Canvas {
    pub fn new(size: (i32, i32)) -> Option<Canvas> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.0,
            biHeight: -size.1, // the first row is the top one, as in cairo
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        // SAFETY: Windows allocates the pixels, four bytes each. They live until `drop`, which first ends the surface on them.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            let surface = ImageSurface::create_for_data_unsafe(pixels.cast(), Format::ARgb32, size.0, size.1, size.0 * 4).ok();
            Some(Canvas { dc, bitmap, old, surface, size })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.surface = None;
        // SAFETY: made in `new`, and nothing else has them.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// What the screen shows at a place without our own windows, and when.
struct Behind {
    at: POINT,
    canvas: Canvas,
}

impl Behind {
    #[cfg_attr(feature = "stage", allow(unused_unsafe))]
    fn take(at: POINT, size: (i32, i32)) -> Option<Behind> {
        let mut canvas = Canvas::new(size)?;
        // SAFETY: into our own pixels; the screen is given back.
        let taken = unsafe {
            let screen = GetDC(null_mut());
            let taken = BitBlt(canvas.dc, 0, 0, size.0, size.1, screen, at.x, at.y, SRCCOPY);
            ReleaseDC(null_mut(), screen);
            GdiFlush();
            taken != 0
        };
        canvas.surface.as_mut()?.mark_dirty();
        #[cfg(feature = "stage")]
        stage(&mut canvas, at);
        taken.then_some(Behind { at, canvas })
    }

    /// Its pixels in this area, if it has all of them.
    fn part(&mut self, at: POINT, (w, h): (i32, i32)) -> Option<Vec<[u8; 4]>> {
        let (x, y, all) = (at.x - self.at.x, at.y - self.at.y, self.canvas.size);
        if x < 0 || y < 0 || x + w > all.0 || y + h > all.1 {
            return None;
        }
        let data = self.canvas.surface.as_mut()?.data().ok()?;
        let rows = data.as_chunks::<4>().0.chunks_exact(all.0 as usize).skip(y as usize).take(h as usize);
        Some(rows.flat_map(|row| &row[x as usize..(x + w) as usize]).copied().collect())
    }
}

/// For tests in Wine, which has nothing behind a window: the screen is this file, whose name begins with its width.
#[cfg(feature = "stage")]
fn stage(canvas: &mut Canvas, at: POINT) {
    let Some(file) = std::env::var_os("STAGE").map(std::path::PathBuf::from) else { return };
    let wide: i32 = file.file_name().and_then(|n| n.to_str()?.split('-').next()?.parse().ok()).expect("a width");
    let (screen, size) = (std::fs::read(file).expect("a picture"), canvas.size);
    let mut data = canvas.surface.as_mut().unwrap().data().unwrap();
    for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at.x + i as i32 % size.0, at.y + i as i32 / size.0);
        pixel.copy_from_slice(screen.get(((y * wide + x) * 4) as usize..).and_then(|p| p.get(..4)).unwrap_or(&[0; 4]));
    }
}

/// A window above the others that is in neither the taskbar nor Alt+Tab. Windows itself mixes its pixels with what is
/// behind it; for glass it is an ordinary window instead, which has that in its own picture.
pub struct Sheet {
    pub window: HWND,
    glass: bool,
    behind: Option<Behind>,
}

/// Whether a window can be glass here: Windows must be able to leave it out when it is asked what the screen shows.
static SEES: AtomicBool = AtomicBool::new(true);

pub fn sees() -> bool {
    SEES.load(Relaxed)
}

/// The build number of Windows.
pub fn build() -> u32 {
    let (mut text, mut len) = ([0u16; 16], 32);
    // SAFETY: `text` is as long as we say.
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut len);
    }
    String::from_utf16_lossy(&text).trim_end_matches('\0').parse().unwrap_or(0)
}

impl Sheet {
    /// `takes_keys`: it can be the active window. The notch never is.
    pub fn new(name: PCWSTR, takes_keys: bool) -> Option<Sheet> {
        static CLASSES: Once = Once::new();
        let square = DWMWCP_DONOTROUND;
        // SAFETY: the class lives as long as the process, everything else as long as its call.
        unsafe {
            let app = GetModuleHandleW(null());
            CLASSES.call_once(|| {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(on_message),
                    hInstance: app,
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
                // before that version, it is black in such a picture
                SEES.store(build() >= 19041 || cfg!(feature = "stage"), Relaxed);
            });
            let flags = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | if takes_keys { 0 } else { WS_EX_NOACTIVATE };
            let window = CreateWindowExW(flags, CLASS, name, WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), app, null());
            DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const square).cast(), 4);
            (!window.is_null()).then_some(Sheet { window, glass: false, behind: None })
        }
    }

    /// Makes it one that can be glass, or not. The price: pictures of the screen, also the user's own, do not have it then.
    /// False if Windows cannot do that.
    pub fn set_glass(&mut self, on: bool) -> bool {
        let on = on && sees();
        if on != self.glass {
            // SAFETY: plain calls on our own window.
            unsafe {
                let flags = GetWindowLongW(self.window, GWL_EXSTYLE) as u32;
                SetWindowLongW(self.window, GWL_EXSTYLE, (if on { flags & !WS_EX_LAYERED } else { flags | WS_EX_LAYERED }) as i32);
                let left_out = SetWindowDisplayAffinity(self.window, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) != 0;
                if on && !left_out && !cfg!(feature = "stage") {
                    eprintln!("ai-notch: no glass: {}", std::io::Error::last_os_error());
                    SEES.store(false, Relaxed);
                    SetWindowLongW(self.window, GWL_EXSTYLE, flags as i32);
                    return false;
                }
                SetWindowRgn(self.window, null_mut(), 0);
            }
            (self.glass, self.behind) = (on, None);
        }
        on
    }

    /// Looks at what is behind this area. Whether it is something else than the last time.
    pub fn look(&mut self, at: POINT, size: (i32, i32)) -> bool {
        let mut new = Behind::take(at, size);
        let pixels = |b: &mut Option<Behind>| b.as_mut().filter(|b| b.canvas.size == size).and_then(|b| b.part(at, size));
        let changed = pixels(&mut new) != pixels(&mut self.behind);
        self.behind = new;
        changed
    }

    /// What one sees in this area through the glass. `known`: as it was at the last look, if that saw all of it.
    pub fn through(&mut self, glass: &Glass, at: POINT, size: (i32, i32), known: bool) -> Option<ImageSurface> {
        if !known || self.behind.as_mut().and_then(|b| b.part(at, size)).is_none() {
            self.look(at, size);
        }
        let mut pixels = self.behind.as_mut()?.part(at, size)?;
        glass.look_through(&mut pixels);
        pixels.iter_mut().for_each(|p| p[3] = 255);
        ImageSurface::create_for_data(pixels.into_flattened(), Format::ARgb32, size.0, size.1, size.0 * 4).ok()
    }

    /// Whether Windows shows us our own picture as what is behind it, although it should not. Then there is no glass.
    pub fn sees_itself(&mut self, shown: &mut Canvas, at: POINT) -> bool {
        let Some(behind) = self.behind.as_mut().and_then(|b| b.part(at, shown.size)) else { return false };
        let Some(Ok(shown)) = shown.surface.as_mut().map(|s| s.data()) else { return false };
        let itself = behind.iter().zip(shown.as_chunks::<4>().0).all(|(a, b)| a[..3] == b[..3]) && behind.iter().any(|p| p[..3] != [0; 3]);
        if itself {
            eprintln!("ai-notch: no glass: Windows does not leave the notch out");
            SEES.store(false, Relaxed);
        }
        itself
    }

    /// Shows these pixels there on the screen. cairo must be done with them. `cut`: what the glass covers, when that or the
    /// place is new.
    pub fn show(&self, canvas: &Canvas, at: POINT, cut: Option<&Glass>) {
        let (size, from) = (SIZE { cx: canvas.size.0, cy: canvas.size.1 }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        // SAFETY: all of it outlives the call. `region` has the layout of RGNDATA, and Windows owns the result.
        unsafe {
            if !self.glass {
                UpdateLayeredWindow(self.window, null_mut(), &at, &size, canvas.dc, &from, 0, &blend, ULW_ALPHA);
                return;
            }
            if let Some(glass) = cut {
                let outline = outline(&glass.cover, size.cx as usize);
                let rows = outline.len() as i32 / 4;
                let mut region = vec![size_of::<RGNDATAHEADER>() as i32, RDH_RECTANGLES as i32, rows, rows * 16, 0, 0, size.cx, size.cy];
                region.extend(outline);
                let region = ExtCreateRegion(null(), region.len() as u32 * 4, region.as_ptr().cast());
                DwmFlush(); // so that the three steps are in the same picture of the screen
                SetWindowRgn(self.window, region, 0);
                SetWindowPos(self.window, null_mut(), at.x, at.y, size.cx, size.cy, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOREDRAW);
            }
            let window = GetDC(self.window);
            BitBlt(window, 0, 0, size.cx, size.cy, canvas.dc, 0, 0, SRCCOPY);
            ReleaseDC(self.window, window);
            GdiFlush();
        }
    }

    pub fn hide(&self) {
        // SAFETY: plain call on our own window.
        unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}

/// The theme it can show: without glass, that one is frosted, and frosted is only see-through.
pub fn theme(cfg: &Config) -> Theme {
    if cfg.theme == Theme::Glass && !sees() { Theme::Frosted } else { cfg.theme }
}

/// The glass for something with this outline, if its theme has any. `drawn`: its frosted body, 60 % solid.
pub fn glass(cfg: &Config, body: Body, drawn: &ImageSurface, scale: f64) -> Option<Glass> {
    let size = (drawn.width() as usize, drawn.height() as usize);
    match theme(cfg) {
        Theme::Glass => Some(Glass::clear(size, body, cfg, scale)),
        Theme::Frosted if sees() => {
            let mut cover = Vec::new();
            drawn.with_data(|d| cover = d.as_chunks::<4>().0.iter().map(|p| (p[3] as u32 * 255 / 153).min(255) as u8).collect()).ok()?;
            Some(Glass::frosted(size, cover, scale))
        }
        _ => None,
    }
}

/// The rows of what is covered as rectangles (left, top, right, bottom): each of the notch's outlines has one stretch per row.
fn outline(cover: &[u8], w: usize) -> Vec<i32> {
    let rows = cover.chunks_exact(w).enumerate().filter_map(|(y, row)| {
        let (first, last) = (row.iter().position(|c| *c > 0)?, row.iter().rposition(|c| *c > 0)?);
        Some([first as i32, y as i32, last as i32 + 1, y as i32 + 1])
    });
    rows.flatten().collect()
}

/// A few words beside the pointer, for what a picture stands for.
pub struct Tip {
    sheet: Sheet,
    says: Option<&'static str>,
}

impl Tip {
    pub fn new() -> Option<Tip> {
        let sheet = Sheet::new(w!("ai-notch tip"), false)?;
        // SAFETY: plain call on our own window. The pointer goes through it.
        unsafe { SetWindowLongW(sheet.window, GWL_EXSTYLE, GetWindowLongW(sheet.window, GWL_EXSTYLE) | WS_EX_TRANSPARENT as i32) };
        Some(Tip { sheet, says: None })
    }

    pub fn hide(&mut self) {
        if self.says.take().is_some() {
            self.sheet.hide();
        }
    }

    pub fn say(&mut self, text: Option<&'static str>, at: POINT) {
        let (Some(text), Some(screen)) = (text, Screen::main()) else { return self.hide() };
        if self.says == Some(text) {
            return;
        }
        let scale = screen.scale;
        let (w, h) = (wide(text, Font::Text, scale) + 16.0, 24.0);
        let size = ((w * scale) as i32, (h * scale) as i32);
        let Some(canvas) = Canvas::new(size) else { return };
        if let Some(cr) = canvas.surface.as_ref().and_then(|s| Context::new(s).ok()) {
            cr.scale(scale, scale);
            rrect(&cr, 0.5, 0.5, w - 1.0, h - 1.0, 6.0);
            let (r, g, b) = rgb(0x17181d);
            cr.set_source_rgb(r, g, b);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            Pen { cr: &cr, scale, shade: None }.write(text, Font::Text, (8.0, 0.0, w - 8.0, h), DT_LEFT, rgb(0xe6e6ea));
        }
        canvas.surface.iter().for_each(|s| s.flush());
        let (x, y) = (at.x + (10.0 * scale) as i32, at.y + (20.0 * scale) as i32);
        let above = y + size.1 > screen.whole.bottom;
        let at = POINT { x: x.min(screen.whole.right - size.0), y: if above { at.y - size.1 - 6 } else { y } };
        self.sheet.show(&canvas, at, None);
        // SAFETY: plain call on our own window.
        unsafe { SetWindowPos(self.sheet.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        self.says = Some(text);
    }
}

thread_local! {
    /// The pointer is on something to click.
    static HAND: Cell<bool> = const { Cell::new(false) };
}

/// Whether the pointer is a hand. Windows asks for that at its next move.
pub fn hand(on: bool) {
    HAND.set(on);
}

/// Here only what cannot wait: messages like these arrive in the middle of other calls. The rest is in `daemon::listen`.
unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: hands on what Windows gave us.
    unsafe {
        let later = |message| {
            PostMessageW(window, message, 0, 0);
            0
        };
        match message {
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => later(MOVED),
            SHELL if w == ABN_FULLSCREENAPP as usize => later(FRONT),
            WM_ACTIVATE if w & 0xffff == WA_INACTIVE as usize => later(LEFT),
            WM_CAPTURECHANGED => later(DROPPED),
            WM_MOUSEACTIVATE if GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 => MA_NOACTIVATE as LRESULT,
            WM_SETCURSOR if HAND.get() => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                1
            }
            WM_ERASEBKGND => 1, // each picture is a whole one
            WM_PAINT => {
                ValidateRect(window, null());
                later(LOST)
            }
            // Alt+F4 on the menu only closes that
            WM_CLOSE if GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE == 0 => later(LEFT),
            WM_DESTROY => {
                let mut bar = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: window, ..Default::default() };
                SHAppBarMessage(ABM_REMOVE, &mut bar);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// The screen without its taskbar. `area` is its size in units that are as big on each screen, `scale` pixels wide.
#[derive(Clone, Copy)]
pub struct Screen {
    pub free: RECT,
    pub whole: RECT,
    pub scale: f64,
    pub area: Pair,
}

impl Screen {
    /// shortcut: always the main one; the notch cannot be dragged to another.
    pub fn main() -> Option<Screen> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: plain queries that fill what they are given.
        unsafe {
            let screen = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            if GetMonitorInfoW(screen, &mut info) == 0 {
                return None;
            }
            GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        let (scale, free) = (dpi as f64 / 96.0, info.rcWork);
        let area = ((free.right - free.left) as f64 / scale, (free.bottom - free.top) as f64 / scale);
        Some(Screen { free, whole: info.rcMonitor, scale, area })
    }

    /// A pixel of the screen, measured from the corner of that area.
    pub fn point(&self, p: POINT) -> Pair {
        ((p.x - self.free.left) as f64 / self.scale, (p.y - self.free.top) as f64 / self.scale)
    }

    /// The pixels for something at a place: where, and how many. Both ends are whole, so that it always reaches the edge.
    pub fn pixels(&self, at: Pair, (w, h): Pair) -> (POINT, (i32, i32)) {
        let px = |v: f64| (v * self.scale).round() as i32;
        let (x, y) = (px(at.0), px(at.1));
        (POINT { x: self.free.left + x, y: self.free.top + y }, (px(at.0 + w) - x, px(at.1 + h) - y))
    }
}

pub type Rgb = (f64, f64, f64);
/// Like `#e6e6ea`.
pub fn rgb(c: u32) -> Rgb {
    let part = |at: u32| (c >> at & 255) as f64 / 255.0;
    (part(16), part(8), part(0))
}

#[derive(Clone, Copy)]
pub enum Font {
    Text,
    Small,
    /// All digits are as wide.
    Mono,
}

impl Font {
    /// SAFETY: `dc` is one, and gets its old font back after this.
    unsafe fn on<T>(self, dc: HDC, scale: f64, work: impl FnOnce() -> T) -> T {
        let (face, high) = match self {
            Font::Text => (w!("Segoe UI"), 12.0),
            Font::Small => (w!("Segoe UI"), 11.0),
            Font::Mono => (w!("Consolas"), 11.0),
        };
        // SAFETY: the font is ours, and let go of before it is deleted.
        unsafe {
            let font = CreateFontW(
                -(high * scale).round() as i32, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, DEFAULT_PITCH as u32, face,
            );
            let old = SelectObject(dc, font);
            let result = work();
            SelectObject(dc, old);
            DeleteObject(font);
            result
        }
    }
}

/// How wide a text is.
pub fn wide(text: &str, font: Font, scale: f64) -> f64 {
    let (text, mut size): (Vec<u16>, _) = (text.encode_utf16().collect(), SIZE::default());
    // SAFETY: the device context is ours, and deleted once.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        font.on(dc, scale, || GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size));
        DeleteDC(dc);
    }
    (size.cx as f64 / scale).ceil()
}

/// What text is written with.
pub struct Pen<'a> {
    pub cr: &'a Context,
    pub scale: f64,
    /// The text has a shadow below it: how light and how strong that is.
    pub shade: Option<(f64, f64)>,
}

impl Pen<'_> {
    /// Writes one line into this area (left, top, width, height), and "…" where it is too long. `side`: DT_LEFT,
    /// DT_CENTER or DT_RIGHT.
    pub fn write(&self, text: &str, font: Font, (x, y, w, h): (f64, f64, f64, f64), side: DRAW_TEXT_FORMAT, color: Rgb) {
        let (cr, px) = (self.cr, |v: f64| (v * self.scale).round());
        let size = (px(w) as i32, px(h) as i32);
        let Some(words) = (size.0 > 0 && size.1 > 0).then(|| words(text, font, self.scale, size, side)).flatten() else { return };
        cr.save().ok();
        cr.identity_matrix();
        if let Some((light, strong)) = self.shade {
            cr.set_source_rgba(light, light, light, strong);
            let _ = cr.mask_surface(&words, px(x), px(y) + self.scale.round());
        }
        cr.set_source_rgb(color.0, color.1, color.2);
        let _ = cr.mask_surface(&words, px(x), px(y));
        cr.restore().ok();
    }
}

/// The colours of text and marks on a theme.
pub struct Ink {
    pub text: Rgb,
    pub dim: Rgb,
    /// For a title in the menu.
    pub title: Rgb,
    pub shade: Option<(f64, f64)>,
    /// Dark on light glass: then these are other ones, too.
    pub light: bool,
    pub approval: Rgb,
    pub error: Rgb,
    pub done: Rgb,
}

impl Ink {
    pub fn of(theme: Theme, cfg: &Config) -> Ink {
        let light = theme == Theme::Glass && cfg.is_light();
        let text = rgb(if light { 0x14151a } else { 0xe6e6ea });
        let (dim, title) = match theme {
            Theme::Dark => (rgb(0x8a8a94), rgb(0x8a8a94)),
            Theme::Frosted => (rgb(0xc8c8d0), rgb(0xc8c8d0)), // there may be something bright behind it
            Theme::Glass => (text, if light { text } else { rgb(0xc8c8d0) }),
        };
        let shade = (theme == Theme::Glass).then_some(if light { (1.0, 0.35) } else { (0.0, 0.45) });
        let [approval, error, done] = if light { [0x7a4600, 0xa01212, 0x0a5a34].map(rgb) } else { [indicator::AMBER, indicator::RED, indicator::GREEN] };
        Ink { text, dim, title, shade, light, approval, error, done }
    }
}

fn words(text: &str, font: Font, scale: f64, size: (i32, i32), side: DRAW_TEXT_FORMAT) -> Option<ImageSurface> {
    let mut canvas = Canvas::new(size)?;
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let mut area = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
    let how = side | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    // SAFETY: white on black into our own pixels.
    unsafe {
        font.on(canvas.dc, scale, || {
            SetTextColor(canvas.dc, 0xff_ffff);
            SetBkMode(canvas.dc, TRANSPARENT as i32);
            DrawTextW(canvas.dc, text.as_mut_ptr(), text.len() as i32, &mut area, how);
            GdiFlush();
        });
    }
    let surface = canvas.surface.as_mut()?;
    surface.mark_dirty();
    let mut words = ImageSurface::create(Format::ARgb32, size.0, size.1).ok()?;
    // Windows leaves the alpha alone: how white a pixel is tells how much of it the text covers
    for (to, from) in words.data().ok()?.as_chunks_mut::<4>().0.iter_mut().zip(surface.data().ok()?.as_chunks::<4>().0) {
        *to = [from[1]; 4];
    }
    Some(words)
}
