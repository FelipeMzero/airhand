//! Windows GDI (`BitBlt`) screen capture fallback.
//!
//! DXGI Desktop Duplication is preferred for performance and GPU zero-copy, but on Windows Server
//! Remote Desktop Services (RDS / Terminal Services) sessions — or environments without WDDM
//! Desktop Duplication — `IDXGIOutput1::DuplicateOutput` fails with `DXGI_ERROR_UNSUPPORTED` or
//! `E_ACCESSDENIED`. This fallback enumerates monitors via `EnumDisplayMonitors` and captures the
//! session desktop into a 32-bpp top-down BGRA DIB section via `BitBlt`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use airhand_proto::session::{CursorShape, CursorVisibility, DisplayInfo};
use anyhow::{Context, Result, anyhow};
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDIBits, GetMonitorInfoW, GetObjectW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFOEXW,
    ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, HCURSOR, HICON,
    ICONINFO,
};
use windows_core::BOOL;

use super::{CaptureUpdate, Capturer, Frame, FramePool};

const MONITORINFOF_PRIMARY: u32 = 1;

struct MonitorDesc {
    name: String,
    rect: RECT,
    primary: bool,
}

unsafe extern "system" fn enum_monitors_proc(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(data.0 as *mut Vec<MonitorDesc>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut _ as *mut _) }.as_bool() {
        let len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..len])
            .trim_start_matches(r"\\.\")
            .to_string();
        let rect = info.monitorInfo.rcMonitor;
        if rect.right > rect.left && rect.bottom > rect.top {
            list.push(MonitorDesc {
                name,
                rect,
                primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
    }
    BOOL(1)
}

fn enumerate_monitors() -> Vec<MonitorDesc> {
    let mut list: Vec<MonitorDesc> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitors_proc),
            LPARAM(&mut list as *mut Vec<MonitorDesc> as isize),
        );
    }
    list.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    list
}

/// Enumerate displays using GDI (`EnumDisplayMonitors`), matching DXGI ordering
/// (primary display first, then left-to-right, top-to-bottom).
/// Runs `desktop::follow()` on a short-lived dedicated thread so Tokio blocking pool threads are not mutated.
pub fn displays() -> Vec<DisplayInfo> {
    let monitors = std::thread::spawn(|| {
        crate::host::desktop::follow();
        enumerate_monitors()
    })
    .join()
    .unwrap_or_else(|_| enumerate_monitors());
    monitors
        .into_iter()
        .enumerate()
        .map(|(i, m)| DisplayInfo {
            index: i as u8,
            name: m.name,
            x: m.rect.left,
            y: m.rect.top,
            width: (m.rect.right - m.rect.left) as u32,
            height: (m.rect.bottom - m.rect.top) as u32,
            primary: m.primary,
        })
        .collect()
}

pub struct GdiCapturer {
    index: u8,
    rect: RECT,
    width: u32,
    height: u32,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *const u8,
    last_hash: Option<u64>,
    last_drawn_hash: Option<u64>,
    last_cursor: Option<isize>,
    last_geo_check: Instant,
}

// GDI handles belong strictly to the capture thread.
unsafe impl Send for GdiCapturer {}

impl Drop for GdiCapturer {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_obj.is_invalid() {
                    SelectObject(self.mem_dc, self.old_obj);
                }
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
        }
    }
}

impl GdiCapturer {
    pub fn open(index: u8) -> Result<Self> {
        crate::host::desktop::follow();
        let monitors = enumerate_monitors();
        let m = monitors
            .get(index as usize)
            .ok_or_else(|| anyhow!("GDI display {index} doesn't exist"))?;
        let width = (m.rect.right - m.rect.left) as u32;
        let height = (m.rect.bottom - m.rect.top) as u32;
        if width == 0 || height == 0 {
            anyhow::bail!("GDI display {index} has zero dimensions");
        }

        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                anyhow::bail!("GetDC(NULL) failed");
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            let _ = ReleaseDC(None, screen_dc);
            if mem_dc.is_invalid() {
                anyhow::bail!("CreateCompatibleDC failed");
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // Negative height = top-down DIB (matches Airhand's top-down BGRA layout).
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(
                Some(mem_dc),
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                None,
                0,
            ) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(mem_dc);
                    return Err(anyhow::Error::from(e).context("CreateDIBSection"));
                }
            };
            if bits_ptr.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem_dc);
                anyhow::bail!("CreateDIBSection returned null pixel buffer");
            }
            let old_obj = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
            Ok(Self {
                index,
                rect: m.rect,
                width,
                height,
                mem_dc,
                bitmap,
                old_obj,
                bits: bits_ptr.cast(),
                last_hash: None,
                last_drawn_hash: None,
                last_cursor: None,
                last_geo_check: Instant::now(),
            })
        }
    }

    fn blit_screen(&self) -> Result<()> {
        // Re-attach if the input desktop switched (UAC / lock screen / logon).
        crate::host::desktop::follow();
        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                anyhow::bail!("GetDC(NULL) failed");
            }
            let res = BitBlt(
                self.mem_dc,
                0,
                0,
                self.width as i32,
                self.height as i32,
                Some(screen_dc),
                self.rect.left,
                self.rect.top,
                SRCCOPY | CAPTUREBLT,
            )
            .context("BitBlt");
            let _ = ReleaseDC(None, screen_dc);
            res
        }
    }

    fn draw_cursor_on_mem_dc(&self) -> (Option<CursorVisibility>, Option<bool>) {
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetCursorInfo(&mut ci) }.is_err() {
            return (None, None);
        }
        let visible = (ci.flags.0 & CURSOR_SHOWING.0) != 0;
        let pt: POINT = ci.ptScreenPos;
        let here = pt.x >= self.rect.left
            && pt.x < self.rect.right
            && pt.y >= self.rect.top
            && pt.y < self.rect.bottom;
        let vis = if visible {
            CursorVisibility::Shown
        } else {
            CursorVisibility::Hidden
        };
        if visible && here && !ci.hCursor.is_invalid() {
            unsafe {
                let hicon = HICON(ci.hCursor.0);
                let mut ii = ICONINFO::default();
                let (hx, hy) = if GetIconInfo(hicon, &mut ii).is_ok() {
                    if !ii.hbmColor.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
                    }
                    if !ii.hbmMask.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
                    }
                    (ii.xHotspot as i32, ii.yHotspot as i32)
                } else {
                    (0, 0)
                };
                let dx = pt.x - self.rect.left - hx;
                let dy = pt.y - self.rect.top - hy;
                let _ = DrawIconEx(self.mem_dc, dx, dy, hicon, 0, 0, 0, None, DI_NORMAL);
            }
        }
        (Some(vis), Some(here))
    }

    fn buffer(&self) -> &[u8] {
        let len = self.width as usize * self.height as usize * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }
    }

    fn copy_to_frame(&self, pool: &mut FramePool) -> Arc<Frame> {
        let mut frame = pool.checkout(self.width, self.height);
        let m = Arc::get_mut(&mut frame).expect("unique");
        m.captured = Instant::now();
        // Downstream fast_image_resize (use_alpha=false) and yuvutils_rs ignore alpha,
        // so copying directly avoids a redundant full-frame scalar pass on every RDS frame.
        m.pixels_mut().copy_from_slice(self.buffer());
        pool.keep(&frame);
        frame
    }
}

/// Extract a 32-bpp unpremultiplied RGBA cursor bitmap from a Win32 `HCURSOR` (color or monochrome).
fn extract_cursor_shape(cursor: HCURSOR) -> Option<CursorShape> {
    if cursor.is_invalid() {
        return None;
    }
    unsafe {
        let mut ii = ICONINFO::default();
        if GetIconInfo(HICON(cursor.0), &mut ii).is_err() {
            return None;
        }
        struct IconBitmaps(HBITMAP, HBITMAP);
        impl Drop for IconBitmaps {
            fn drop(&mut self) {
                unsafe {
                    if !self.0.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(self.0.0));
                    }
                    if !self.1.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(self.1.0));
                    }
                }
            }
        }
        let _guard = IconBitmaps(ii.hbmColor, ii.hbmMask);
        let ref_bmp = if !ii.hbmColor.is_invalid() {
            ii.hbmColor
        } else if !ii.hbmMask.is_invalid() {
            ii.hbmMask
        } else {
            return None;
        };
        let mut bm = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(ref_bmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let is_mono = ii.hbmColor.is_invalid();
        let w = bm.bmWidth.max(0) as u32;
        let h = if is_mono {
            (bm.bmHeight.max(0) / 2) as u32
        } else {
            bm.bmHeight.max(0) as u32
        };
        if w == 0 || h == 0 || w > 256 || h > 256 {
            return None;
        }
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let _ = ReleaseDC(None, screen_dc);
        if mem_dc.is_invalid() {
            return None;
        }
        let read_bgra = |bmp: HBITMAP, rows: u32| -> Option<Vec<u8>> {
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(rows as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut buf = vec![0u8; (w * rows * 4) as usize];
            let got = GetDIBits(
                mem_dc,
                bmp,
                0,
                rows,
                Some(buf.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            (got > 0).then_some(buf)
        };

        let rgba = if !is_mono {
            let color = read_bgra(ii.hbmColor, h);
            let mask = if !ii.hbmMask.is_invalid() {
                read_bgra(ii.hbmMask, h)
            } else {
                None
            };
            let _ = DeleteDC(mem_dc);
            let mut buf = color?;
            let has_alpha = buf.chunks_exact(4).any(|px| px[3] != 0);
            for (idx, px) in buf.chunks_exact_mut(4).enumerate() {
                let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
                let alpha = if has_alpha {
                    a
                } else if let Some(m) = &mask {
                    let m_off = idx * 4;
                    if m[m_off] == 0 { 0xFF } else { 0x00 }
                } else {
                    0xFF
                };
                px[0] = r;
                px[1] = g;
                px[2] = b;
                px[3] = alpha;
            }
            buf
        } else {
            let mask = read_bgra(ii.hbmMask, h * 2);
            let _ = DeleteDC(mem_dc);
            let mask = mask?;
            let plane = (w * h * 4) as usize;
            let and_plane = &mask[..plane];
            let xor_plane = &mask[plane..plane * 2];
            let mut out = vec![0u8; plane];
            for i in (0..plane).step_by(4) {
                let and_set = and_plane[i] != 0;
                let xor_set = xor_plane[i] != 0;
                match (and_set, xor_set) {
                    (false, false) => {
                        // Opaque black
                        out[i + 3] = 0xFF;
                    }
                    (false, true) => {
                        // Opaque white
                        out[i] = 0xFF;
                        out[i + 1] = 0xFF;
                        out[i + 2] = 0xFF;
                        out[i + 3] = 0xFF;
                    }
                    (true, true) => {
                        // Inverted (e.g. I-beam cursor): render crisp dark pixel with white halo readability
                        out[i] = 0x10;
                        out[i + 1] = 0x10;
                        out[i + 2] = 0x10;
                        out[i + 3] = 0xFF;
                    }
                    (true, false) => {
                        // Transparent
                    }
                }
            }
            out
        };

        Some(CursorShape {
            width: w as u16,
            height: h as u16,
            hot_x: (ii.xHotspot as u16).min(w as u16 - 1),
            hot_y: (ii.yHotspot as u16).min(h as u16 - 1),
            rgba,
        })
    }
}

/// Full-coverage 64-bit word FNV-1a hash over the BGRA buffer (no skipped columns, so 1px carets always update).
fn frame_hash(buf: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let chunks = buf.chunks_exact(8);
    let rem = chunks.remainder();
    for chunk in chunks {
        let v = u64::from_ne_bytes(chunk.try_into().unwrap());
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in rem {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl Capturer for GdiCapturer {
    fn next(
        &mut self,
        timeout: Duration,
        pool: &mut FramePool,
        draw: bool,
    ) -> Result<CaptureUpdate> {
        if self.last_geo_check.elapsed() >= Duration::from_secs(1) {
            self.last_geo_check = Instant::now();
            let monitors = enumerate_monitors();
            match monitors.get(self.index as usize) {
                Some(m) if m.rect == self.rect => {}
                _ => anyhow::bail!("GDI display geometry changed"),
            }
        }
        self.blit_screen()?;
        let raw_hash = frame_hash(self.buffer());
        let mut update = CaptureUpdate::default();

        if self.last_hash != Some(raw_hash) {
            self.last_hash = Some(raw_hash);
            update.frame = Some(self.copy_to_frame(pool));
        }

        if draw {
            let (vis, here) = self.draw_cursor_on_mem_dc();
            update.cursor_visibility = vis;
            update.cursor_here = here;
            let drawn_hash = frame_hash(self.buffer());
            if self.last_drawn_hash != Some(drawn_hash) || update.frame.is_some() {
                self.last_drawn_hash = Some(drawn_hash);
                update.drawn = Some(self.copy_to_frame(pool));
            }
        } else {
            self.last_drawn_hash = None;
            let mut ci = CURSORINFO {
                cbSize: std::mem::size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetCursorInfo(&mut ci) }.is_ok() {
                let visible = (ci.flags.0 & CURSOR_SHOWING.0) != 0;
                let pt = ci.ptScreenPos;
                update.cursor_visibility = Some(if visible {
                    CursorVisibility::Shown
                } else {
                    CursorVisibility::Hidden
                });
                let here = pt.x >= self.rect.left
                    && pt.x < self.rect.right
                    && pt.y >= self.rect.top
                    && pt.y < self.rect.bottom;
                update.cursor_here = Some(here);
                if visible && here && !ci.hCursor.is_invalid() {
                    let key = ci.hCursor.0 as isize;
                    if self.last_cursor != Some(key) {
                        self.last_cursor = Some(key);
                        update.cursor_shape = extract_cursor_shape(ci.hCursor);
                    }
                }
            }
        }

        if update.frame.is_none() && update.drawn.is_none() {
            std::thread::sleep(timeout.min(Duration::from_millis(33)));
        }
        Ok(update)
    }
}
