//! Loads the sprite sheets of pets (`pet.rs`) from files, with the picture loader of GTK or of Windows.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cairo::{Context, Filter, Format, ImageSurface, Operator};

use crate::pet::{DURATIONS, IDLE, Pet, RUNNING, STORE_H};
use crate::state::Agent;

type Rect = (i32, i32, i32, i32);

fn from_sheet(sheet: &mut ImageSurface) -> Option<Pet> {
    let cell_w = sheet.width() / 8;
    let cell_h = cell_w * 208 / 192;
    if cell_w == 0 || sheet.height() < cell_h * (RUNNING as i32 + 1) {
        return None;
    }
    // one bounding box over every frame we use, so the character keeps one scale and position
    let mut frames = Vec::new();
    for (row, durations) in DURATIONS {
        for col in 0..durations.len() {
            let cell = (col as i32 * cell_w, row as i32 * cell_h, cell_w, cell_h);
            // an empty cell: the sheet doesn't have this frame
            frames.extend(opaque_bounds(sheet, cell).map(|bounds| (row, cell, bounds)));
        }
    }
    let (x0, y0, x1, y1) = frames.iter().map(|f| f.2).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    let mut rows: HashMap<usize, Vec<_>> = HashMap::new();
    for (row, (x, y, ..), _) in frames {
        rows.entry(row).or_default().push(small(sheet, (x + x0, y + y0, x1 - x0 + 1, y1 - y0 + 1))?);
    }
    rows.contains_key(&IDLE).then_some(Pet { rows })
}

/// Bounding box (inclusive, from the corner of the cell) of pixels with alpha > 24, or None for an empty cell.
fn opaque_bounds(sheet: &mut ImageSurface, (left, top, w, h): Rect) -> Option<Rect> {
    let stride = sheet.stride() as usize;
    let px = sheet.data().ok()?;
    let mut b: Option<Rect> = None;
    for y in 0..h {
        for x in 0..w {
            if px[(top + y) as usize * stride + (left + x) as usize * 4 + 3] > 24 {
                b = Some(match b {
                    None => (x, y, x, y),
                    Some((a, bb, c, d)) => (a.min(x), bb.min(y), c.max(x), d.max(y)),
                });
            }
        }
    }
    b
}

/// This part of the sheet, `STORE_H` high.
fn small(sheet: &ImageSurface, (x, y, w, h): Rect) -> Option<ImageSurface> {
    let draw = |from: &ImageSurface, at: (i32, i32), size: (i32, i32), scale: (f64, f64)| {
        let to = ImageSurface::create(Format::ARgb32, size.0, size.1).ok()?;
        let cr = Context::new(&to).ok()?;
        cr.scale(scale.0, scale.1);
        cr.set_operator(Operator::Source);
        cr.set_source_surface(from, -at.0 as f64, -at.1 as f64).ok()?;
        cr.source().set_filter(Filter::Best);
        cr.paint().ok()?;
        Some(to)
    };
    let alone = draw(sheet, (x, y), (w, h), (1.0, 1.0))?; // so that nothing of the next cell gets into its rim
    let wide = ((w as f64 * STORE_H as f64 / h as f64).round() as i32).max(1);
    draw(&alone, (0, 0), (wide, STORE_H), (wide as f64 / w as f64, STORE_H as f64 / h as f64))
}

#[cfg(unix)]
fn read(path: &Path) -> Result<ImageSurface, String> {
    let sheet = gtk::gdk_pixbuf::Pixbuf::from_file(path).map_err(|e| {
        let hint = if path.extension().is_some_and(|e| e == "webp") { " (WebP needs webp-pixbuf-loader)" } else { "" };
        format!("{e}{hint}")
    })?;
    let (w, h, stride, n) = (sheet.width(), sheet.height(), sheet.rowstride() as usize, sheet.n_channels() as usize);
    if !sheet.has_alpha() {
        return Err("it has no transparent background".into());
    }
    let src = sheet.read_pixel_bytes();
    let mut surface = ImageSurface::create(Format::ARgb32, w, h).map_err(|e| e.to_string())?;
    let to_stride = surface.stride() as usize;
    let mut dst = surface.data().map_err(|e| e.to_string())?;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let s = &src[y * stride + x * n..];
            let a = s[3] as u32;
            let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            let o = y * to_stride + x * 4;
            dst[o..o + 4].copy_from_slice(&[pm(s[2]), pm(s[1]), pm(s[0]), a as u8]); // BGRA (LE ARGB32)
        }
    }
    drop(dst);
    Ok(surface)
}

/// With the Windows Imaging Component, which reads PNG, and WebP where Microsoft's extension for that is there (it comes
/// with Windows 11). Its functions that need no COM objects of our own; `windows-sys` has none of them.
#[cfg(windows)]
fn read(path: &Path) -> Result<ImageSurface, String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::GENERIC_READ;
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows_sys::core::{GUID, HRESULT, IUnknown_Vtbl};

    type Object = *mut c_void;
    #[link(name = "windowscodecs")]
    unsafe extern "system" {
        fn WICCreateImagingFactory_Proxy(version: u32, factory: *mut Object) -> HRESULT;
        fn IWICImagingFactory_CreateDecoderFromFilename_Proxy(factory: Object, name: *const u16, vendor: *const GUID, access: u32, options: i32, decoder: *mut Object) -> HRESULT;
        fn IWICBitmapDecoder_GetFrame_Proxy(decoder: Object, index: u32, frame: *mut Object) -> HRESULT;
        fn WICConvertBitmapSource(format: *const GUID, from: Object, to: *mut Object) -> HRESULT;
        fn IWICBitmapSource_GetSize_Proxy(source: Object, w: *mut u32, h: *mut u32) -> HRESULT;
        fn IWICBitmapSource_CopyPixels_Proxy(source: Object, part: *const c_void, stride: u32, len: u32, to: *mut u8) -> HRESULT;
    }
    const VERSION: u32 = 0x236;
    const PREMULTIPLIED_BGRA: GUID = GUID::from_u128(0x6fddc324_4e03_4bfe_b185_3d77768dc910);

    /// Gives an object back at the end.
    struct Held(Object);
    impl Drop for Held {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: every COM object begins with a pointer to this table.
                unsafe { ((**(self.0 as *mut *mut IUnknown_Vtbl)).Release)(self.0) };
            }
        }
    }
    let good = |result: HRESULT| if result >= 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(result).to_string()) };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let [mut factory, mut decoder, mut frame, mut pixels] = [(); 4].map(|_| Held(null_mut()));
    let (mut w, mut h) = (0, 0);
    // SAFETY: as in Microsoft's `wincodec.h`. Each object is used only after it was made, and `data` is as long as we say.
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        good(WICCreateImagingFactory_Proxy(VERSION, &mut factory.0))?;
        good(IWICImagingFactory_CreateDecoderFromFilename_Proxy(factory.0, name.as_ptr(), null(), GENERIC_READ, 0, &mut decoder.0))?;
        good(IWICBitmapDecoder_GetFrame_Proxy(decoder.0, 0, &mut frame.0))?;
        good(WICConvertBitmapSource(&PREMULTIPLIED_BGRA, frame.0, &mut pixels.0))?;
        good(IWICBitmapSource_GetSize_Proxy(pixels.0, &mut w, &mut h))?;
        let mut surface = ImageSurface::create(Format::ARgb32, w as i32, h as i32).map_err(|e| e.to_string())?;
        let stride = surface.stride() as u32;
        let mut data = surface.data().map_err(|e| e.to_string())?;
        good(IWICBitmapSource_CopyPixels_Proxy(pixels.0, null(), stride, data.len() as u32, data.as_mut_ptr()))?;
        drop(data);
        Ok(surface)
    }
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
    match read(path) {
        Ok(mut sheet) => from_sheet(&mut sheet).or_else(|| {
            eprintln!("ai-notch: {} is not a pet sprite sheet (8 columns, 192:208 cells)", path.display());
            None
        }),
        Err(e) => {
            eprintln!("ai-notch: cannot load {}: {e}", path.display());
            None
        }
    }
}

/// First sprite sheet found under `~/.codex/pets` (the ChatGPT app's downloaded pets).
fn codex_pet() -> Option<Pet> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".codex")))?;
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

pub fn load(agent: Agent) -> Option<Pet> {
    if let Some(dir) = crate::config::folder().map(|f| f.join("pets")) {
        for ext in ["png", "webp"] {
            let p = dir.join(format!("{}.{ext}", slug(agent)));
            if p.is_file()
                && let Some(pet) = load_file(&p) {
                    return Some(pet);
                }
        }
    }
    match agent {
        Agent::Codex => codex_pet(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mascot::Scene;
    use crate::pet::WAITING;

    #[test]
    fn sprite_sheet_loads_every_scene() {
        // a synthetic sheet: 8 columns × 8 rows of opaque 192×208 cells
        let mut sheet = ImageSurface::create(Format::ARgb32, 8 * 192, 8 * 208).unwrap();
        sheet.data().unwrap().fill(255);
        let pet = from_sheet(&mut sheet).unwrap();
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
    /// The same picture as `claude` has in the program, so the loader gets every pixel right.
    #[test]
    fn a_file_is_read_pixel_by_pixel() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/claude");
        let mut picture = read(&assets.join("working.png")).unwrap();
        let raw = std::fs::read(assets.join("working.argb")).unwrap();
        let pixels = picture.data().unwrap();
        assert_eq!(pixels.len(), raw.len());
        assert!(pixels.iter().zip(&raw).all(|(a, b)| a.abs_diff(*b) <= 1));
        assert!(read(&assets.join("nothing.png")).is_err());
    }

    #[test]
    fn a_small_frame_keeps_to_its_cell() {
        let mut sheet = ImageSurface::create(Format::ARgb32, 40, 20).unwrap();
        let stride = sheet.stride() as usize;
        let mut data = sheet.data().unwrap();
        (0..20).for_each(|y| data[y * stride..y * stride + 20 * 4].fill(255)); // the left half is white
        drop(data);
        let mut right = small(&sheet, (20, 0, 20, 20)).unwrap();
        assert!((right.width(), right.height()) == (STORE_H, STORE_H) && right.data().unwrap().iter().all(|b| *b == 0));
        assert_eq!(opaque_bounds(&mut sheet, (10, 0, 20, 20)), Some((0, 0, 9, 19)));
    }
}
