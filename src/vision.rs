//! Fixed-position screen templates and full-monitor OCR. No screen data is captured outside a user
//! requested template capture or a visual wait.
use crate::sequence::Screen;
use serde::{Deserialize, Serialize};

const WIDTH: i32 = 96;
const HEIGHT: i32 = 64;
const STRIDE: usize = 4;
const SAMPLES: usize = (WIDTH as usize / STRIDE) * (HEIGHT as usize / STRIDE);
const CHANNELS: usize = SAMPLES * 3;
pub const TEXT_WIDTH: i32 = 640;
pub const TEXT_HEIGHT: i32 = 160;
const MAX_CAPTURE_EDGE: i32 = 8192;
const MAX_CAPTURE_PIXELS: i64 = 16_777_216;
const OCR_MAX_WIDTH: usize = 1920;
const OCR_MAX_HEIGHT: usize = 1080;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub rect: Screen,
    pub rgb: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub full_screen: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl Pattern {
    pub fn valid(&self) -> bool {
        if let Some(text) = &self.text {
            return (if self.full_screen {
                capture_size_valid(self.rect)
            } else {
                self.rect.valid()
                    && self.rect.width == TEXT_WIDTH
                    && self.rect.height == TEXT_HEIGHT
            }) && self.rgb.is_empty()
                && text.len() <= 128
                && !crate::ocr::words(text).is_empty();
        }
        !self.full_screen
            && self.rect.valid()
            && self.rect.width == WIDTH
            && self.rect.height == HEIGHT
            && self.rgb.len() == CHANNELS
            && self
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|pixel| {
                    pixel
                        .iter()
                        .zip(&self.rgb[..3])
                        .any(|(a, b)| a.abs_diff(*b) > 24)
                })
                .count()
                >= SAMPLES / 10
    }

    pub fn matches(&self, rgb: &[u8]) -> bool {
        if self.text.is_some() || !self.valid() || rgb.len() != CHANNELS {
            return false;
        }
        let mut errors = 0;
        let mut sum = 0;
        let (reference, _) = self.rgb.as_chunks::<3>();
        let (current, _) = rgb.as_chunks::<3>();
        for (a, b) in reference.iter().zip(current) {
            let distance: u32 = a
                .iter()
                .zip(b)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            sum += distance;
            errors += usize::from(distance > 60);
        }
        sum <= (CHANNELS * 8) as u32 && errors <= SAMPLES / 20
    }
}

pub fn capture() -> Result<Pattern, String> {
    let (x, y) = pointer()?;
    let rect = Screen {
        x: x.checked_sub(WIDTH / 2)
            .ok_or("Cursor outside capture area.")?,
        y: y.checked_sub(HEIGHT / 2)
            .ok_or("Cursor outside capture area.")?,
        width: WIDTH,
        height: HEIGHT,
    };
    let p = Pattern {
        rect,
        rgb: sample(rect)?,
        text: None,
        full_screen: false,
    };
    if !p.valid() {
        return Err("Choose a distinctive, non-uniform image.".into());
    }
    Ok(p)
}

/// Select a fixed text-reading region centered around the cursor, fitting
/// inside the monitor. No image is stored in the sequence for a text rule.
pub fn capture_text() -> Result<Pattern, String> {
    let (x, y) = pointer()?;
    let (_, monitors) = crate::native::layout();
    let m = monitors
        .into_iter()
        .find(|m| m.contains(x, y) && m.width >= TEXT_WIDTH && m.height >= TEXT_HEIGHT)
        .ok_or("Choose a monitor large enough for the OCR region.")?;
    let rect = Screen {
        x: x.saturating_sub(TEXT_WIDTH / 2)
            .clamp(m.x, m.x + m.width - TEXT_WIDTH),
        y: y.saturating_sub(TEXT_HEIGHT / 2)
            .clamp(m.y, m.y + m.height - TEXT_HEIGHT),
        width: TEXT_WIDTH,
        height: TEXT_HEIGHT,
    };
    Ok(Pattern {
        rect,
        rgb: vec![],
        text: Some(String::new()),
        full_screen: false,
    })
}

/// Select the entire monitor beneath the cursor; the target text need not be visible.
pub fn capture_full_text() -> Result<Pattern, String> {
    let (x, y) = pointer()?;
    let (_, monitors) = crate::native::layout();
    let rect = monitors
        .into_iter()
        .find(|m| m.contains(x, y) && capture_size_valid(*m))
        .ok_or("Choose a supported monitor (up to 8192 pixels per edge and 16 MP).")?;
    Ok(Pattern {
        rect,
        rgb: vec![],
        text: Some(String::new()),
        full_screen: true,
    })
}

#[cfg(windows)]
fn pointer() -> Result<(i32, i32), String> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT::default();
    // SAFETY: p is an initialized, writable point.
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return Err("Cannot read cursor position.".into());
    }
    Ok((p.x, p.y))
}

#[cfg(windows)]
pub fn sample(rect: Screen) -> Result<Vec<u8>, String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    if rect.width != WIDTH || rect.height != HEIGHT || !inside_desktop(rect) {
        return Err("The captured screen region is no longer available.".into());
    }
    // SAFETY: GetDC borrows the desktop DC until ReleaseDC. The coordinates
    // are bounded by the current desktop; no handles are retained.
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return Err("Cannot access the screen.".into());
        }
        let mut rgb = Vec::with_capacity(CHANNELS);
        let mut success = true;
        for y in (0..HEIGHT).step_by(STRIDE) {
            for x in (0..WIDTH).step_by(STRIDE) {
                let p = GetPixel(dc, rect.x + x, rect.y + y);
                if p == u32::MAX {
                    success = false;
                    break;
                }
                rgb.extend([p as u8, (p >> 8) as u8, (p >> 16) as u8]);
            }
            if !success {
                break;
            }
        }
        ReleaseDC(null_mut(), dc);
        if success {
            Ok(rgb)
        } else {
            Err("Screen capture failed.".into())
        }
    }
}

#[cfg(target_os = "linux")]
fn pointer() -> Result<(i32, i32), String> {
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let root = conn.setup().roots[screen].root;
    let p = conn
        .query_pointer(root)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    Ok((i32::from(p.root_x), i32::from(p.root_y)))
}

#[cfg(target_os = "linux")]
fn capture_rgb(rect: Screen) -> Result<Vec<u8>, String> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder},
    };
    if !inside_desktop(rect) {
        return Err("The captured screen region is no longer available.".into());
    }
    let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let setup = conn.setup();
    let root = &setup.roots[screen];
    let visual = root
        .allowed_depths
        .iter()
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == root.root_visual)
        .ok_or("No root visual.")?;
    let format = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == root.root_depth)
        .ok_or("No root pixel format.")?;
    if format.bits_per_pixel != 32
        || visual.red_mask != 0xff0000
        || visual.green_mask != 0xff00
        || visual.blue_mask != 0xff
    {
        return Err("Visual wait requires a standard 32-bit X11 TrueColor screen.".into());
    }
    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            root.root,
            i16::try_from(rect.x).map_err(|_| "Capture x outside X11 range.")?,
            i16::try_from(rect.y).map_err(|_| "Capture y outside X11 range.")?,
            rect.width as u16,
            rect.height as u16,
            u32::MAX,
        )
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    if reply.data.len() != (rect.width * rect.height * 4) as usize {
        return Err("Unexpected screen capture layout.".into());
    }
    let mut rgb = Vec::with_capacity((rect.width * rect.height * 3) as usize);
    for bytes in reply.data.as_chunks::<4>().0 {
        let p = if setup.image_byte_order == ImageOrder::LSB_FIRST {
            u32::from_le_bytes(*bytes)
        } else {
            u32::from_be_bytes(*bytes)
        };
        rgb.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    Ok(rgb)
}

#[cfg(target_os = "linux")]
pub fn sample(rect: Screen) -> Result<Vec<u8>, String> {
    if rect.width != WIDTH || rect.height != HEIGHT {
        return Err("Invalid image template area.".into());
    }
    let full = capture_rgb(rect)?;
    let mut rgb = Vec::with_capacity(CHANNELS);
    for y in (0..HEIGHT as usize).step_by(STRIDE) {
        for x in (0..WIDTH as usize).step_by(STRIDE) {
            let i = (y * WIDTH as usize + x) * 3;
            rgb.extend_from_slice(&full[i..i + 3]);
        }
    }
    Ok(rgb)
}

#[cfg(windows)]
fn capture_rgb(rect: Screen) -> Result<Vec<u8>, String> {
    use std::{mem::size_of, ptr::null_mut};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };
    if !inside_desktop(rect) {
        return Err("The captured screen region is no longer available.".into());
    }
    let mut pixels = vec![0_u8; (rect.width * rect.height * 4) as usize];
    // SAFETY: all GDI objects belong to this function and are released below.
    // The DIB buffer has room for every 32-bit pixel, with no row padding.
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return Err("Cannot access the screen.".into());
        }
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            ReleaseDC(null_mut(), dc);
            return Err("Cannot create capture context.".into());
        }
        let bitmap = CreateCompatibleBitmap(dc, rect.width, rect.height);
        if bitmap.is_null() {
            DeleteDC(memory);
            ReleaseDC(null_mut(), dc);
            return Err("Cannot create capture bitmap.".into());
        }
        let previous = SelectObject(memory, bitmap);
        let mut ok = !previous.is_null()
            && BitBlt(
                memory,
                0,
                0,
                rect.width,
                rect.height,
                dc,
                rect.x,
                rect.y,
                SRCCOPY,
            ) != 0;
        if !previous.is_null() {
            SelectObject(memory, previous);
        }
        if ok {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: rect.width,
                biHeight: -rect.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            ok = GetDIBits(
                dc,
                bitmap,
                0,
                rect.height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            ) == rect.height;
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(null_mut(), dc);
        if !ok {
            return Err("Screen capture failed.".into());
        }
    }
    let mut rgb = Vec::with_capacity((rect.width * rect.height * 3) as usize);
    for p in pixels.as_chunks::<4>().0 {
        rgb.extend([p[2], p[1], p[0]]);
    }
    Ok(rgb)
}

pub fn read_text(rect: Screen) -> Result<String, String> {
    if rect.width != TEXT_WIDTH || rect.height != TEXT_HEIGHT {
        return Err("Invalid OCR area.".into());
    }
    crate::ocr::recognize(
        &capture_rgb(rect)?,
        rect.width as usize,
        rect.height as usize,
    )
}

/// Scan a whole saved monitor, not arbitrary off-screen or oversized regions.
pub fn read_screen_text(rect: Screen) -> Result<String, String> {
    if !capture_size_valid(rect) || !crate::native::layout().1.contains(&rect) {
        return Err("The full-screen OCR monitor changed. Recapture it in the editor.".into());
    }
    let rgb = capture_rgb(rect)?;
    let (rgb, width, height) = fit_ocr(rgb, rect.width as usize, rect.height as usize);
    crate::ocr::recognize_screen(&rgb, width, height)
}

fn fit_ocr(rgb: Vec<u8>, width: usize, height: usize) -> (Vec<u8>, usize, usize) {
    if width <= OCR_MAX_WIDTH && height <= OCR_MAX_HEIGHT {
        return (rgb, width, height);
    }
    let (w, h) = if width * OCR_MAX_HEIGHT >= height * OCR_MAX_WIDTH {
        (OCR_MAX_WIDTH, (height * OCR_MAX_WIDTH / width).max(1))
    } else {
        ((width * OCR_MAX_HEIGHT / height).max(1), OCR_MAX_HEIGHT)
    };
    let mut resized = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let from = (y * height / h * width + x * width / w) * 3;
            resized.extend_from_slice(&rgb[from..from + 3]);
        }
    }
    (resized, w, h)
}

fn capture_size_valid(rect: Screen) -> bool {
    rect.valid()
        && rect.width <= MAX_CAPTURE_EDGE
        && rect.height <= MAX_CAPTURE_EDGE
        && i64::from(rect.width) * i64::from(rect.height) <= MAX_CAPTURE_PIXELS
}

fn inside_desktop(rect: Screen) -> bool {
    if !capture_size_valid(rect) {
        return false;
    }
    let (_, monitors) = crate::native::layout();
    monitors.iter().any(|m| {
        m.contains(rect.x, rect.y) && m.contains(rect.x + rect.width - 1, rect.y + rect.height - 1)
    })
}

#[test]
fn full_screen_pattern_requires_text_and_bounded_dimensions() {
    let mut p = Pattern {
        rect: Screen {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        rgb: vec![],
        text: Some("LEVEL UP".into()),
        full_screen: true,
    };
    assert!(p.valid());
    p.full_screen = false;
    assert!(!p.valid());
    p.full_screen = true;
    p.rect.width = 100_000;
    assert!(!p.valid());
    p.rect.width = 1920;
    p.text = None;
    assert!(!p.valid());
}

#[test]
fn full_screen_resize_preserves_aspect_and_pixel_bounds() {
    let (rgb, w, h) = fit_ocr(vec![42; 2560 * 1440 * 3], 2560, 1440);
    assert_eq!((w, h), (1920, 1080));
    assert_eq!(rgb.len(), w * h * 3);
    assert!(rgb.iter().all(|&v| v == 42));
}

#[test]
fn rejects_missing_or_different_image() {
    let mut rgb = vec![40; CHANNELS];
    rgb[CHANNELS / 2..].fill(220);
    let p = Pattern {
        rect: Screen {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        },
        rgb: rgb.clone(),
        text: None,
        full_screen: false,
    };
    assert!(p.matches(&rgb));
    assert!(!p.matches(&[]));
    assert!(!p.matches(&vec![100; CHANNELS]));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "isolated Xvfb only"]
fn x11_integration_full_screen_capture() -> Result<(), String> {
    let rect = crate::native::layout()
        .1
        .into_iter()
        .next()
        .ok_or("No monitor")?;
    let rgb = capture_rgb(rect)?;
    assert_eq!(rgb.len(), rect.width as usize * rect.height as usize * 3);
    Ok(())
}
