//! System Informer–style drag-to-find crosshair window picker:
//! - Starts immediately on pointer press (`on_pointer_pressed`) on the toolbar crosshair button.
//! - Once dragged past the Windows drag threshold (`SM_CXDRAG`/`SM_CYDRAG`), lowers the main
//!   Argus window behind other windows (preserving `WS_EX_TOPMOST` when pinned), highlights the
//!   hovered target window with a click-through layered frame (`UpdateLayeredWindow`), and tracks
//!   a crisp click-through crosshair reticle at the cursor.
//! - Releases on left mouse button up to resolve the owning PID via
//!   `argus_core::app_windows::pick_at`. Also supports click-then-click when clicked without
//!   dragging, and `Escape` / right-click to cancel.

use std::mem::size_of;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use argus_core::app_windows::{PickedWindow, pick_at};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    MONITOR_DEFAULTTONEAREST, MonitorFromRect, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GWL_EXSTYLE,
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, HTTRANSPARENT, HWND_BOTTOM, HWND_TOP,
    HWND_TOPMOST, IsWindow, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW,
    SM_CXDRAG, SM_CXVIRTUALSCREEN, SM_CYDRAG, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW, WS_DISABLED,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

static PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);

const fn premul_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let pr = ((r as u32 * a as u32 + 127) / 255) as u8;
    let pg = ((g as u32 * a as u32 + 127) / 255) as u8;
    let pb = ((b as u32 * a as u32 + 127) / 255) as u8;
    u32::from_le_bytes([pb, pg, pr, a])
}

const OUTER_STROKE: u32 = premul_bgra(12, 24, 38, 150);
const ACCENT_BORDER: u32 = premul_bgra(56, 189, 248, 238);
const INNER_TINT: u32 = premul_bgra(56, 189, 248, 24);
const RETICLE_OUTLINE: u32 = premul_bgra(12, 24, 38, 210);
const RETICLE_CORE: u32 = premul_bgra(56, 189, 248, 255);

#[derive(Clone, Debug)]
pub struct PickResult {
    pub pid: u32,
    pub title: String,
}

struct ActiveGuard;

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        PICKER_ACTIVE.store(false, Ordering::Release);
    }
}

/// Attempts to claim the single active picker slot. Returns `false` if a pick session is already
/// running (for example, when `on_click` fires right after `on_pointer_pressed`).
pub fn try_begin_pick() -> bool {
    PICKER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

fn primary_vk() -> i32 {
    if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
        VK_RBUTTON.0 as i32
    } else {
        VK_LBUTTON.0 as i32
    }
}

fn secondary_vk() -> i32 {
    if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
        VK_LBUTTON.0 as i32
    } else {
        VK_RBUTTON.0 as i32
    }
}

fn key_down(vk: i32) -> bool {
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

fn cursor_pos() -> POINT {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    pt
}

fn drag_threshold() -> (i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_CXDRAG).max(2),
            GetSystemMetrics(SM_CYDRAG).max(2),
        )
    }
}

fn find_main_hwnd() -> Option<HWND> {
    unsafe { FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("Argus")) }
        .ok()
        .filter(|h| !h.is_invalid() && unsafe { IsWindow(Some(*h)) }.as_bool())
}

fn pump_thread_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn restore_main_window(hwnd: Option<HWND>, lowered: bool, keep_topmost: bool) {
    let Some(hwnd) = hwnd else {
        return;
    };
    if !lowered {
        return;
    }
    unsafe {
        let insert_after = if keep_topmost { HWND_TOPMOST } else { HWND_TOP };
        let _ = SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Runs a drag-to-pick (or click-then-click fallback) window targeting session on a background
/// Win32 thread. Must be called only after `try_begin_pick()` returned `true`.
pub fn run_pick_session() -> Option<PickResult> {
    let _guard = ActiveGuard;
    let self_pid = std::process::id();
    let main_hwnd = find_main_hwnd();
    let keep_topmost = main_hwnd.is_some_and(|h| {
        (unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0) != 0
    });

    let origin = cursor_pos();
    let (tx, ty) = drag_threshold();
    let mut lowered = false;
    let mut dragged = false;
    let mut last_target: Option<PickedWindow> = None;
    let mut overlay = Overlay::default();
    let mut reticle = Reticle::default();

    let started_pressed = key_down(primary_vk());
    let deadline = Instant::now() + Duration::from_secs(20);

    // Phase 1: Press-and-drag mode (primary button held from PointerPressed).
    if started_pressed {
        while Instant::now() < deadline {
            pump_thread_messages();
            if key_down(VK_ESCAPE.0 as i32) || key_down(secondary_vk()) {
                overlay.destroy();
                reticle.destroy();
                restore_main_window(main_hwnd, lowered, keep_topmost);
                return None;
            }

            let now = cursor_pos();
            if !dragged
                && ((now.x - origin.x).abs() >= tx || (now.y - origin.y).abs() >= ty)
            {
                dragged = true;
                if let Some(hwnd) = main_hwnd
                    && unsafe {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_BOTTOM),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        )
                    }
                    .is_ok()
                {
                    lowered = true;
                }
            }

            if dragged {
                reticle.show_at(now.x, now.y);
                let picked = pick_at(now.x, now.y, Some(self_pid));
                last_target = picked;
                match picked {
                    Some(target) => overlay.show(target.bounds),
                    None => overlay.hide(),
                }
            }

            if !key_down(primary_vk()) {
                if dragged {
                    let picked = pick_at(now.x, now.y, Some(self_pid)).or(last_target.take());
                    overlay.destroy();
                    reticle.destroy();
                    restore_main_window(main_hwnd, lowered, keep_topmost);
                    return picked.map(|t| PickResult {
                        pid: t.pid,
                        title: format!("PID {}", t.pid),
                    });
                }
                // Released without dragging -> gracefully fall through to click-then-click mode.
                break;
            }

            std::thread::sleep(Duration::from_millis(16));
        }
    }

    // Phase 2: Click-then-click fallback (user clicked without dragging or triggered via keyboard).
    while Instant::now() < deadline {
        pump_thread_messages();
        if key_down(VK_ESCAPE.0 as i32) || key_down(secondary_vk()) {
            overlay.destroy();
            reticle.destroy();
            restore_main_window(main_hwnd, lowered, keep_topmost);
            return None;
        }

        let now = cursor_pos();
        reticle.show_at(now.x, now.y);
        let picked = pick_at(now.x, now.y, Some(self_pid));
        last_target = picked;
        match picked {
            Some(target) => overlay.show(target.bounds),
            None => overlay.hide(),
        }

        if key_down(primary_vk()) {
            let result = pick_at(now.x, now.y, Some(self_pid)).or(last_target.take());
            // Wait briefly for release so the click doesn't leak into Argus after restoring.
            let wait_up = Instant::now() + Duration::from_millis(400);
            while key_down(primary_vk()) && Instant::now() < wait_up {
                pump_thread_messages();
                std::thread::sleep(Duration::from_millis(12));
            }
            overlay.destroy();
            reticle.destroy();
            restore_main_window(main_hwnd, lowered, keep_topmost);
            return result.map(|t| PickResult {
                pid: t.pid,
                title: format!("PID {}", t.pid),
            });
        }

        std::thread::sleep(Duration::from_millis(16));
    }

    overlay.destroy();
    reticle.destroy();
    restore_main_window(main_hwnd, lowered, keep_topmost);
    None
}

#[derive(Default)]
struct Overlay {
    hwnd: Option<HWND>,
    shown: bool,
    last_bounds: Option<[i32; 4]>,
}

impl Overlay {
    fn ensure_window(&mut self) -> Option<HWND> {
        if let Some(hwnd) = self.hwnd
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            return Some(hwnd);
        }
        static CLASS: OnceLock<bool> = OnceLock::new();
        let hinstance = unsafe { GetModuleHandleW(None) }.ok()?;
        let registered = *CLASS.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(overlay_proc),
                hInstance: hinstance.into(),
                lpszClassName: w!("ArgusReactorPickerOverlay"),
                ..Default::default()
            };
            unsafe { RegisterClassExW(&wc) != 0 }
        });
        if !registered {
            return None;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                w!("ArgusReactorPickerOverlay"),
                w!(""),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
        }
        .ok()?;
        self.hwnd = Some(hwnd);
        self.shown = false;
        self.last_bounds = None;
        Some(hwnd)
    }

    fn show(&mut self, raw_bounds: [i32; 4]) {
        let Some(bounds) = clamp_bounds(raw_bounds) else {
            self.hide();
            return;
        };
        if self.shown && self.last_bounds == Some(bounds) {
            return;
        }
        let Some(hwnd) = self.ensure_window() else {
            return;
        };
        let width = (bounds[2] - bounds[0]) as usize;
        let height = (bounds[3] - bounds[1]) as usize;
        let border = dpi_border(bounds);

        if !update_layered_bitmap(hwnd, bounds[0], bounds[1], width, height, |pixels| {
            paint_frame(pixels, width, height, border);
        }) {
            return;
        }
        self.last_bounds = Some(bounds);
        if !self.shown {
            self.shown = true;
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn hide(&mut self) {
        if self.shown
            && let Some(hwnd) = self.hwnd
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        self.shown = false;
        self.last_bounds = None;
    }

    fn destroy(&mut self) {
        self.shown = false;
        self.last_bounds = None;
        if let Some(hwnd) = self.hwnd.take()
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Crisp 32x32 click-through crosshair reticle following the pointer across all monitors.
#[derive(Default)]
struct Reticle {
    hwnd: Option<HWND>,
    shown: bool,
    last_pos: Option<(i32, i32)>,
}

const RETICLE_SIZE: usize = 33;

impl Reticle {
    fn ensure_window(&mut self) -> Option<HWND> {
        if let Some(hwnd) = self.hwnd
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            return Some(hwnd);
        }
        static CLASS: OnceLock<bool> = OnceLock::new();
        let hinstance = unsafe { GetModuleHandleW(None) }.ok()?;
        let registered = *CLASS.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(overlay_proc),
                hInstance: hinstance.into(),
                lpszClassName: w!("ArgusReactorPickerReticle"),
                ..Default::default()
            };
            unsafe { RegisterClassExW(&wc) != 0 }
        });
        if !registered {
            return None;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                w!("ArgusReactorPickerReticle"),
                w!(""),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                RETICLE_SIZE as i32,
                RETICLE_SIZE as i32,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
        }
        .ok()?;
        self.hwnd = Some(hwnd);
        self.shown = false;
        self.last_pos = None;
        Some(hwnd)
    }

    fn show_at(&mut self, cx: i32, cy: i32) {
        if self.shown && self.last_pos == Some((cx, cy)) {
            return;
        }
        let Some(hwnd) = self.ensure_window() else {
            return;
        };
        let half = (RETICLE_SIZE / 2) as i32;
        let x = cx - half;
        let y = cy - half;
        if !self.shown {
            if !update_layered_bitmap(hwnd, x, y, RETICLE_SIZE, RETICLE_SIZE, |pixels| {
                paint_reticle(pixels, RETICLE_SIZE);
            }) {
                return;
            }
            self.shown = true;
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        } else {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        self.last_pos = Some((cx, cy));
    }

    fn destroy(&mut self) {
        self.shown = false;
        self.last_pos = None;
        if let Some(hwnd) = self.hwnd.take()
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Drop for Reticle {
    fn drop(&mut self) {
        self.destroy();
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
}

fn clamp_bounds(bounds: [i32; 4]) -> Option<[i32; 4]> {
    let [mut left, mut top, mut right, mut bottom] = bounds;
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    if vw > 0 && vh > 0 {
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        left = left.max(vx);
        top = top.max(vy);
        right = right.min(vx + vw);
        bottom = bottom.min(vy + vh);
    }
    let width = right.saturating_sub(left);
    let height = bottom.saturating_sub(top);
    (width > 0 && height > 0 && width <= 16_384 && height <= 16_384)
        .then_some([left, top, right, bottom])
}

fn dpi_border(bounds: [i32; 4]) -> usize {
    let rect = RECT {
        left: bounds[0],
        top: bounds[1],
        right: bounds[2],
        bottom: bounds[3],
    };
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    if !monitor.is_invalid() {
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    }
    ((3 * dpi_x + 48) / 96).clamp(2, 8) as usize
}

fn paint_frame(pixels: &mut [u32], width: usize, height: usize, border: usize) {
    debug_assert_eq!(pixels.len(), width * height);
    if width == 0 || height == 0 {
        return;
    }
    if width <= 2 || height <= 2 {
        pixels.fill(ACCENT_BORDER);
        return;
    }
    pixels.fill(INNER_TINT);

    pixels[..width].fill(OUTER_STROKE);
    pixels[(height - 1) * width..].fill(OUTER_STROKE);
    for y in 1..height - 1 {
        let row = &mut pixels[y * width..(y + 1) * width];
        row[0] = OUTER_STROKE;
        row[width - 1] = OUTER_STROKE;
    }

    let inner_end_x = (1 + border).min(width / 2);
    let inner_end_y = (1 + border).min(height / 2);
    for y in 1..inner_end_y {
        pixels[y * width + 1..(y + 1) * width - 1].fill(ACCENT_BORDER);
        let bottom = height - 1 - y;
        pixels[bottom * width + 1..(bottom + 1) * width - 1].fill(ACCENT_BORDER);
    }
    for y in inner_end_y..height.saturating_sub(inner_end_y) {
        let row = &mut pixels[y * width..(y + 1) * width];
        row[1..inner_end_x].fill(ACCENT_BORDER);
        row[width - inner_end_x..width - 1].fill(ACCENT_BORDER);
    }
}

fn paint_reticle(pixels: &mut [u32], size: usize) {
    pixels.fill(0);
    let mid = size / 2;
    let r_outer = (mid as f32) - 5.0;
    for y in 0..size {
        for x in 0..size {
            let dx = x as isize - mid as isize;
            let dy = y as isize - mid as isize;
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            let on_ring = (dist - r_outer).abs() <= 1.25;
            let on_axis = (dx == 0 && dy.abs() >= 3 && dy.abs() <= mid as isize - 1)
                || (dy == 0 && dx.abs() >= 3 && dx.abs() <= mid as isize - 1);
            let on_outline = (dx.abs() <= 1 && dy.abs() >= 3 && dy.abs() <= mid as isize)
                || (dy.abs() <= 1 && dx.abs() >= 3 && dx.abs() <= mid as isize)
                || (dist - r_outer).abs() <= 2.2;
            if on_ring || on_axis {
                pixels[y * size + x] = RETICLE_CORE;
            } else if on_outline {
                pixels[y * size + x] = RETICLE_OUTLINE;
            }
        }
    }
}

fn update_layered_bitmap(
    hwnd: HWND,
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    paint: impl FnOnce(&mut [u32]),
) -> bool {
    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return false;
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if mem_dc.is_invalid() {
        unsafe {
            let _ = ReleaseDC(None, screen_dc);
        }
        return false;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let Ok(dib) =
        (unsafe { CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) })
    else {
        unsafe {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
        }
        return false;
    };
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(dib.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
        }
        return false;
    }

    let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u32>(), width * height) };
    paint(pixels);

    let old = unsafe { SelectObject(mem_dc, dib.into()) };
    let pos = POINT { x: left, y: top };
    let size = SIZE {
        cx: width as i32,
        cy: height as i32,
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let ok = unsafe {
        UpdateLayeredWindow(
            hwnd,
            Some(screen_dc),
            Some(&pos),
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    .is_ok();

    unsafe {
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_layered_frame_and_crosshair_reticle() {
        let mut frame = vec![0u32; 20 * 20];
        paint_frame(&mut frame, 20, 20, 3);
        assert_eq!(frame[0], OUTER_STROKE);
        assert_eq!(frame[20 + 1], ACCENT_BORDER);
        assert_eq!(frame[10 * 20 + 10], INNER_TINT);

        let mut reticle = vec![0u32; RETICLE_SIZE * RETICLE_SIZE];
        paint_reticle(&mut reticle, RETICLE_SIZE);
        let mid = RETICLE_SIZE / 2;
        assert_eq!(reticle[mid * RETICLE_SIZE + mid], 0);
        assert_eq!(reticle[(mid - 5) * RETICLE_SIZE + mid], RETICLE_CORE);
    }
}
