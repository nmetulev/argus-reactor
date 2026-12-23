//! Native Windows host lifecycle services:
//! - Single-instance mutex (`CreateMutexW`) + activating existing instance window
//! - Global hotkey registration (`RegisterHotKey`) with real Win32 `WM_HOTKEY` message pump
//! - Autostart (HKCU Run)
//! - Auto-updater ML-DSA post-quantum signature verification via `argus-update-signature`
//!   using real `updater.pqPubkeys` from `resources/app.json`
//! - Default-heap compaction (`HeapCompact`)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use argus_update_signature::PublicKey;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Memory::{GetProcessHeap, HEAP_FLAGS, HeapCompact};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, SW_RESTORE,
    SetForegroundWindow, ShowWindow, WM_HOTKEY,
};
use windows::core::{HSTRING, w};

const APP_JSON: &str = include_str!("../../resources/app.json");

static PQ_KEYS: OnceLock<Vec<PublicKey>> = OnceLock::new();

/// Loads and decodes the real ML-DSA-65 `updater.pqPubkeys` from `resources/app.json` (read-only).
pub fn pq_pubkeys() -> &'static [PublicKey] {
    PQ_KEYS.get_or_init(|| {
        let Ok(root) = serde_json::from_str::<serde_json::Value>(APP_JSON) else {
            return Vec::new();
        };
        root["updater"]["pqPubkeys"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(PublicKey::decode)
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Finds and restores/activates an existing Argus main window.
pub fn activate_existing_argus_window() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("Argus")) {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

/// Holds the single-instance Win32 mutex for the process lifetime.
pub struct SingleInstanceGuard {
    handle: Option<HANDLE>,
    pub already_running: bool,
}

impl SingleInstanceGuard {
    pub fn acquire(identifier: &str) -> Self {
        let name = HSTRING::from(format!("Local\\{identifier}.SingleInstance"));
        unsafe {
            match CreateMutexW(None, false, &name) {
                Ok(h) => {
                    let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                    Self {
                        handle: Some(h),
                        already_running: exists,
                    }
                }
                Err(_) => Self {
                    handle: None,
                    already_running: false,
                },
            }
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

/// Manages a background `RegisterHotKey` worker thread with a real Win32 `WM_HOTKEY` message pump.
pub struct GlobalHotkey {
    active: Arc<AtomicBool>,
}

impl Default for GlobalHotkey {
    fn default() -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl GlobalHotkey {
    pub fn set_enabled(&self, enabled: bool) {
        if enabled == self.active.load(Ordering::Relaxed) {
            return;
        }
        if enabled {
            self.active.store(true, Ordering::Relaxed);
            let flag = self.active.clone();
            std::thread::spawn(move || unsafe {
                let mods = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0);
                let registered = RegisterHotKey(None, 1, mods, 0x41 /* 'A' */).is_ok();
                let mut msg = MSG::default();
                while flag.load(Ordering::Relaxed) {
                    let _ = MsgWaitForMultipleObjects(None, false, 150, QS_ALLINPUT);
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        if msg.message == WM_HOTKEY && msg.wParam.0 == 1 {
                            let _ = activate_existing_argus_window();
                        }
                    }
                }
                if registered {
                    let _ = UnregisterHotKey(None, 1);
                }
            });
        } else {
            self.active.store(false, Ordering::Relaxed);
        }
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

/// Updates the current user's HKCU Run entry for autostart.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = format!("\"{}\" --hidden", exe.display());
    unsafe {
        let mut hkey = Default::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_READ | KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        let res = if enabled {
            let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, w!("ArgusReactor"), Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| e.to_string())
        } else {
            let _ = RegDeleteValueW(hkey, w!("ArgusReactor"));
            Ok(())
        };
        let _ = RegCloseKey(hkey);
        res
    }
}

/// Compacts the process default heap when hiding to tray to reduce memory pressure.
pub fn compact_default_heap() -> usize {
    unsafe {
        if let Ok(heap) = GetProcessHeap() {
            HeapCompact(heap, HEAP_FLAGS(0))
        } else {
            0
        }
    }
}

/// Verifies a post-quantum ML-DSA-65 update signature against the real embedded
/// `updater.pqPubkeys` from `resources/app.json`.
pub fn verify_pq_update_signature(version: &str, signature_b64: &str, payload: &[u8]) -> bool {
    let keys = pq_pubkeys();
    if keys.is_empty() {
        return false;
    }
    argus_update_signature::verify(
        keys,
        argus_update_signature::Artifact::ReleaseNotes,
        version,
        payload,
        signature_b64,
    )
    .is_ok()
}

/// Summarizes updater signature verification readiness for the Update dialog.
pub fn updater_security_summary() -> String {
    let pq_count = pq_pubkeys().len();
    let self_check_ok = !verify_pq_update_signature("0.0.0", "invalid", b"probe");
    format!(
        "Argus v{} · ML-DSA-65 PQ keys loaded: {pq_count} · Verifier ready: {}",
        env!("CARGO_PKG_VERSION"),
        if self_check_ok && pq_count > 0 { "OK" } else { "ERR" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_pq_pubkeys_decode_from_app_json() {
        let keys = pq_pubkeys();
        assert!(
            !keys.is_empty(),
            "resources/app.json must provide valid ML-DSA-65 updater.pqPubkeys"
        );
        assert!(!verify_pq_update_signature("0.9.2", "invalid", b"hello"));
    }

    #[test]
    fn single_instance_and_heap_compact_succeed() {
        let g = SingleInstanceGuard::acquire("dev.argus.taskmanager.test.unit");
        assert!(!g.already_running);
        let _ = compact_default_heap();
    }
}
