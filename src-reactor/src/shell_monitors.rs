//! Native Win32 resident system components:
//! - System Tray icon (`Shell_NotifyIconW`) handling `WM_TRAY_CALLBACK` (`WM_LBUTTONUP` /
//!   `WM_LBUTTONDBLCLK` restore main window, `WM_RBUTTONUP` native `TrackPopupMenu`)
//! - Quick-Panel flyout overlay (`ArgusReactorQuickPanel`)
//! - Floating Desktop Monitor window with live opacity / topmost / click-through updates
//! - Taskbar Monitor overlay anchored to `Shell_TrayWnd` with live offset updates

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use argus_core::Snapshot;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GWL_EXSTYLE, GWLP_USERDATA, GetClientRect,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST,
    IDI_APPLICATION, LWA_ALPHA, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::components_ui::{DeskStyle, TaskbarStyle};
use crate::host_lifecycle;

const WM_TRAY_CALLBACK: u32 = WM_APP + 42;
const WM_UPDATE_TEXT: u32 = WM_APP + 43;

const CMD_OPEN: usize = 1001;
const CMD_QUICK_PANEL: usize = 1002;
const CMD_QUIT: usize = 1005;

/// Manages the native Win32 Tray Icon, Quick-Panel flyout, Floating Desktop Monitor, and Taskbar Monitor.
pub struct ShellMonitors {
    tray_hwnd: Arc<std::sync::Mutex<isize>>,
    tray_active: Arc<AtomicBool>,
    quick_hwnd: Arc<std::sync::Mutex<isize>>,
    quick_text: Arc<std::sync::Mutex<String>>,
    desk_hwnd: Arc<std::sync::Mutex<isize>>,
    desk_text: Arc<std::sync::Mutex<String>>,
    taskbar_hwnd: Arc<std::sync::Mutex<isize>>,
    taskbar_text: Arc<std::sync::Mutex<String>>,
}

impl Default for ShellMonitors {
    fn default() -> Self {
        Self {
            tray_hwnd: Arc::new(std::sync::Mutex::new(0)),
            tray_active: Arc::new(AtomicBool::new(false)),
            quick_hwnd: Arc::new(std::sync::Mutex::new(0)),
            quick_text: Arc::new(std::sync::Mutex::new(String::from("Argus Quick Panel"))),
            desk_hwnd: Arc::new(std::sync::Mutex::new(0)),
            desk_text: Arc::new(std::sync::Mutex::new(String::from("Argus"))),
            taskbar_hwnd: Arc::new(std::sync::Mutex::new(0)),
            taskbar_text: Arc::new(std::sync::Mutex::new(String::from("Argus"))),
        }
    }
}

impl ShellMonitors {
    pub fn set_tray_enabled(&self, enabled: bool) {
        if enabled == self.tray_active.load(Ordering::Relaxed) {
            return;
        }
        if enabled {
            self.tray_active.store(true, Ordering::Relaxed);
            let hwnd_slot = self.tray_hwnd.clone();
            let active = self.tray_active.clone();
            let quick_hwnd = self.quick_hwnd.clone();
            let quick_text = self.quick_text.clone();
            std::thread::spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let cls = w!("ArgusReactorTrayHost");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(tray_wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: cls,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                let tray_ctx = Arc::new((quick_hwnd, quick_text));
                let user_ptr = Arc::into_raw(tray_ctx) as *const core::ffi::c_void;
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    cls,
                    w!("ArgusTray"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinst.into()),
                    Some(user_ptr),
                ) else {
                    let _ = Arc::from_raw(
                        user_ptr
                            as *const (
                                Arc<std::sync::Mutex<isize>>,
                                Arc<std::sync::Mutex<String>>,
                            ),
                    );
                    active.store(false, Ordering::Relaxed);
                    return;
                };
                if let Ok(mut g) = hwnd_slot.lock() {
                    *g = hwnd.0 as isize;
                }
                let mut nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                    uCallbackMessage: WM_TRAY_CALLBACK,
                    hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
                    ..Default::default()
                };
                write_tip(&mut nid.szTip, "Argus");
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                if let Ok(mut g) = hwnd_slot.lock() {
                    *g = 0;
                }
                active.store(false, Ordering::Relaxed);
            });
        } else {
            self.close_hwnd(&self.tray_hwnd);
        }
    }

    pub fn set_quick_panel_open(&self, open: bool) {
        if open {
            open_quick_panel_overlay(self.quick_hwnd.clone(), self.quick_text.clone());
        } else {
            self.close_hwnd(&self.quick_hwnd);
        }
    }

    pub fn update_tray_tooltip(&self, snap: &Snapshot) {
        if !self.tray_active.load(Ordering::Relaxed) {
            return;
        }
        let raw = self.tray_hwnd.lock().map(|g| *g).unwrap_or(0);
        if raw == 0 {
            return;
        }
        let mem_pct = if snap.system.mem_total > 0 {
            (snap.system.mem_used as f64 / snap.system.mem_total as f64) * 100.0
        } else {
            0.0
        };
        let tip = format!("Argus · CPU {:.0}% · Mem {:.0}%", snap.system.cpu, mem_pct);
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: HWND(raw as *mut core::ffi::c_void),
                uID: 1,
                uFlags: NIF_TIP,
                ..Default::default()
            };
            write_tip(&mut nid.szTip, &tip);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn set_desktop_monitor(
        &self,
        enabled: bool,
        topmost: bool,
        click_through: bool,
        opacity: u8,
    ) {
        if enabled {
            if self.desk_hwnd.lock().map(|g| *g != 0).unwrap_or(false) {
                self.update_desktop_properties(topmost, click_through, opacity);
                return;
            }
            spawn_overlay_window(
                w!("ArgusReactorDeskMonitor"),
                self.desk_hwnd.clone(),
                self.desk_text.clone(),
                24,
                24,
                210,
                56,
                topmost,
                click_through,
                opacity,
            );
        } else {
            self.close_hwnd(&self.desk_hwnd);
        }
    }

    /// Applies opacity, topmost, and click-through changes live to an open Floating Desktop Monitor HWND.
    pub fn update_desktop_properties(&self, topmost: bool, click_through: bool, opacity: u8) {
        let raw = self.desk_hwnd.lock().map(|g| *g).unwrap_or(0);
        if raw == 0 {
            return;
        }
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        let alpha = ((opacity.clamp(30, 100) as u32 * 255) / 100) as u8;
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if click_through {
                ex |= WS_EX_TRANSPARENT.0;
            } else {
                ex &= !WS_EX_TRANSPARENT.0;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
            let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(
                hwnd,
                Some(z),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    pub fn set_taskbar_monitor(&self, enabled: bool, offset_px: i32) {
        if enabled {
            if self.taskbar_hwnd.lock().map(|g| *g != 0).unwrap_or(false) {
                self.update_taskbar_offset(offset_px);
                return;
            }
            let (x, y, h) = taskbar_geometry(offset_px);
            spawn_overlay_window(
                w!("ArgusReactorTaskbarMonitor"),
                self.taskbar_hwnd.clone(),
                self.taskbar_text.clone(),
                x,
                y,
                190,
                h,
                true,
                false,
                94,
            );
        } else {
            self.close_hwnd(&self.taskbar_hwnd);
        }
    }

    /// Repositions an already-open Taskbar Monitor HWND live when offset changes.
    pub fn update_taskbar_offset(&self, offset_px: i32) {
        let raw = self.taskbar_hwnd.lock().map(|g| *g).unwrap_or(0);
        if raw == 0 {
            return;
        }
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        let (x, y, h) = taskbar_geometry(offset_px);
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 190, h, SWP_NOACTIVATE);
        }
    }

    pub fn update_monitors(
        &self,
        snap: &Snapshot,
        desk_style: DeskStyle,
        taskbar_style: TaskbarStyle,
    ) {
        let mem_pct = if snap.system.mem_total > 0 {
            (snap.system.mem_used as f64 / snap.system.mem_total as f64) * 100.0
        } else {
            0.0
        };
        let desk_str = match desk_style {
            DeskStyle::List | DeskStyle::Curves | DeskStyle::Gauges => {
                format!("CPU {:.0}%\nMEM {:.0}%", snap.system.cpu, mem_pct)
            }
            DeskStyle::Strip => format!("CPU {:.0}% · MEM {:.0}%", snap.system.cpu, mem_pct),
        };
        let tb_str = match taskbar_style {
            TaskbarStyle::Figures => format!("{:.0}% / {:.0}%", snap.system.cpu, mem_pct),
            _ => format!("CPU {:.0}% · MEM {:.0}%", snap.system.cpu, mem_pct),
        };
        let quick_str = format!(
            "Argus Quick Panel\nCPU: {:.1}%  ·  Memory: {:.0}%\nProcesses: {}  ·  Threads: {}",
            snap.system.cpu, mem_pct, snap.system.process_count, snap.system.thread_count
        );
        if let Ok(mut t) = self.desk_text.lock() {
            *t = desk_str;
        }
        if let Ok(mut t) = self.taskbar_text.lock() {
            *t = tb_str;
        }
        if let Ok(mut t) = self.quick_text.lock() {
            *t = quick_str;
        }
        self.repaint(&self.desk_hwnd);
        self.repaint(&self.taskbar_hwnd);
        self.repaint(&self.quick_hwnd);
        self.update_tray_tooltip(snap);
    }

    fn repaint(&self, slot: &Arc<std::sync::Mutex<isize>>) {
        let raw = slot.lock().map(|g| *g).unwrap_or(0);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut core::ffi::c_void)),
                    WM_UPDATE_TEXT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn close_hwnd(&self, slot: &Arc<std::sync::Mutex<isize>>) {
        let raw = slot.lock().map(|g| *g).unwrap_or(0);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut core::ffi::c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

impl Drop for ShellMonitors {
    fn drop(&mut self) {
        self.close_hwnd(&self.tray_hwnd);
        self.close_hwnd(&self.quick_hwnd);
        self.close_hwnd(&self.desk_hwnd);
        self.close_hwnd(&self.taskbar_hwnd);
    }
}

fn taskbar_geometry(offset_px: i32) -> (i32, i32, i32) {
    unsafe {
        if let Ok(tb) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            let mut rc = RECT::default();
            if GetWindowRect(tb, &mut rc).is_ok() {
                return (
                    (rc.right - 340 + offset_px).max(rc.left + 8),
                    rc.top + 4,
                    (rc.bottom - rc.top - 8).max(28),
                );
            }
        }
    }
    (40, 40, 36)
}

fn open_quick_panel_overlay(
    hwnd_slot: Arc<std::sync::Mutex<isize>>,
    text_slot: Arc<std::sync::Mutex<String>>,
) {
    if hwnd_slot.lock().map(|g| *g != 0).unwrap_or(false) {
        return;
    }
    let mut work = RECT::default();
    let (x, y) = unsafe {
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            Default::default(),
        )
        .is_ok()
        {
            ((work.right - 296).max(work.left), (work.bottom - 116).max(work.top))
        } else {
            (80, 80)
        }
    };
    spawn_overlay_window(
        w!("ArgusReactorQuickPanel"),
        hwnd_slot,
        text_slot,
        x,
        y,
        280,
        100,
        true,
        false,
        96,
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_overlay_window(
    class_name: PCWSTR,
    hwnd_slot: Arc<std::sync::Mutex<isize>>,
    text_slot: Arc<std::sync::Mutex<String>>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    topmost: bool,
    click_through: bool,
    opacity_pct: u8,
) {
    let class_wide: Vec<u16> = unsafe { class_name.as_wide().to_vec() };
    std::thread::spawn(move || unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let mut cls_nul = class_wide;
        cls_nul.push(0);
        let cls = PCWSTR(cls_nul.as_ptr());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
        if topmost {
            ex |= WS_EX_TOPMOST;
        }
        if click_through {
            ex |= WS_EX_TRANSPARENT;
        }
        let user_ptr = Arc::into_raw(text_slot) as *const core::ffi::c_void;
        let Ok(hwnd) = CreateWindowExW(
            ex,
            cls,
            w!("ArgusMonitor"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            Some(user_ptr),
        ) else {
            let _ = Arc::from_raw(user_ptr as *const std::sync::Mutex<String>);
            return;
        };
        let alpha = ((opacity_pct.clamp(30, 100) as u32 * 255) / 100) as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        if topmost {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if let Ok(mut g) = hwnd_slot.lock() {
            *g = hwnd.0 as isize;
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Ok(mut g) = hwnd_slot.lock() {
            *g = 0;
        }
    });
}

type TrayCtx = (Arc<std::sync::Mutex<isize>>, Arc<std::sync::Mutex<String>>);

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam.0 as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                let _ = host_lifecycle::activate_existing_argus_window();
            } else if ev == WM_RBUTTONUP {
                unsafe {
                    if let Ok(hmenu) = CreatePopupMenu() {
                        let _ = AppendMenuW(hmenu, MF_STRING, CMD_OPEN, w!("Open Argus"));
                        let _ = AppendMenuW(hmenu, MF_STRING, CMD_QUICK_PANEL, w!("Quick Panel"));
                        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                        let _ = AppendMenuW(hmenu, MF_STRING, CMD_QUIT, w!("Exit Argus"));
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetForegroundWindow(hwnd);
                        let cmd = TrackPopupMenu(
                            hmenu,
                            TPM_RETURNCMD | TPM_RIGHTBUTTON,
                            pt.x,
                            pt.y,
                            Some(0),
                            hwnd,
                            None,
                        )
                        .0 as usize;
                        let _ = DestroyMenu(hmenu);
                        match cmd {
                            CMD_OPEN => {
                                let _ = host_lifecycle::activate_existing_argus_window();
                            }
                            CMD_QUICK_PANEL => {
                                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayCtx;
                                if !ptr.is_null() {
                                    let (qh, qt) = &*ptr;
                                    let cur = qh.lock().map(|g| *g).unwrap_or(0);
                                    if cur != 0 {
                                        let _ = PostMessageW(
                                            Some(HWND(cur as *mut core::ffi::c_void)),
                                            WM_CLOSE,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    } else {
                                        open_quick_panel_overlay(qh.clone(), qt.clone());
                                    }
                                }
                            }
                            CMD_QUIT => {
                                if let Ok(main_hwnd) =
                                    FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("Argus"))
                                {
                                    let _ = PostMessageW(
                                        Some(main_hwnd),
                                        WM_CLOSE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayCtx;
            if !ptr.is_null() {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = Arc::from_raw(ptr);
                }
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
            LRESULT(0)
        }
        WM_UPDATE_TEXT => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let brush = unsafe { CreateSolidBrush(COLORREF(0x0024_2424)) };
            unsafe { FillRect(hdc, &rc, brush) };
            let _ = unsafe { DeleteObject(brush.into()) };
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
                as *const std::sync::Mutex<String>;
            if !ptr.is_null() {
                let text = unsafe { &*ptr }
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let mut wide: Vec<u16> = text.encode_utf16().collect();
                unsafe {
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, COLORREF(0x00F5_F5F5));
                    let mut text_rc = RECT {
                        left: rc.left + 8,
                        top: rc.top + 6,
                        right: rc.right - 8,
                        bottom: rc.bottom - 6,
                    };
                    DrawTextW(hdc, &mut wide, &mut text_rc, Default::default());
                }
            }
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
                as *const std::sync::Mutex<String>;
            if !ptr.is_null() {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = Arc::from_raw(ptr);
                }
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn write_tip(dst: &mut [u16; 128], text: &str) {
    dst.fill(0);
    for (slot, ch) in dst.iter_mut().take(127).zip(text.encode_utf16()) {
        *slot = ch;
    }
}
