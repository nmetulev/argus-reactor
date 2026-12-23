//! CLI options matching `src-gpui`'s test-harness and headless flags (`--hidden`, `--test`,
//! `--identifier`, `--page`, `--stop-after`) plus `--smoke-test`.

use argus_view_logic::page::Page;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, HWND_BOTTOM, IsWindowVisible,
    SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow,
};
use windows::core::{BOOL, HSTRING};

#[derive(Clone, Debug)]
pub struct Options {
    pub hidden: bool,
    pub test: bool,
    pub smoke_test: bool,
    pub identifier: String,
    pub page: Option<Page>,
    pub stop_after_ms: Option<u64>,
}

impl Options {
    pub fn parse() -> Self {
        Self::parse_from(std::env::args().skip(1))
    }

    pub fn parse_from<I, S>(iter: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = iter.into_iter().map(Into::into).collect();
        let value = |name: &str| -> Option<String> {
            args.iter()
                .position(|s| s == name)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let identifier = value("--identifier").unwrap_or_else(default_identifier);
        let page = value("--page").and_then(|p| Page::named(&p));
        let stop_after_ms = value("--stop-after").and_then(|s| s.parse().ok());

        Self {
            hidden: args.iter().any(|s| s == "--hidden"),
            test: args.iter().any(|s| s == "--test"),
            smoke_test: args.iter().any(|s| s == "--smoke-test"),
            identifier,
            page,
            stop_after_ms,
        }
    }
}

pub fn default_identifier() -> String {
    if cfg!(debug_assertions) {
        argus_app::config::development_identifier(env!("CARGO_MANIFEST_DIR"))
    } else {
        argus_app::config::identifier().into()
    }
}

/// Applies the isolated AppUserModelID for this instance (`--identifier`), matching `src-gpui`.
pub fn apply_process_identifier(identifier: &str) {
    let wide = HSTRING::from(identifier);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&wide);
    }
}

/// Captures the foreground window before launch so `--test` mode can restore focus if WinUI
/// briefly activates our window on first show.
pub fn capture_foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Sends all visible top-level windows belonging to the current process to the bottom of the
/// z-order without activating them (and hides them if `hide` is true, as in `--hidden --test`),
/// then restores the prior foreground window if needed.
pub fn demote_test_window_to_bottom(prior_foreground: isize, hide: bool) -> bool {
    struct Ctx {
        pid: u32,
        hide: bool,
        demoted: bool,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        let mut window_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut window_pid));
            if window_pid == ctx.pid && IsWindowVisible(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
                if ctx.hide {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                ctx.demoted = true;
            }
        }
        BOOL(1)
    }

    let mut ctx = Ctx {
        pid: std::process::id(),
        hide,
        demoted: false,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM((&mut ctx as *mut Ctx) as isize));
        if ctx.demoted && prior_foreground != 0 {
            let prior = HWND(prior_foreground as *mut core::ffi::c_void);
            if IsWindowVisible(prior).as_bool() {
                let _ = SetForegroundWindow(prior);
            }
        }
    }
    ctx.demoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_test_harness_cli_flags() {
        let opts = Options::parse_from([
            "--hidden",
            "--test",
            "--identifier",
            "dev.argus.taskmanager.test.gate3",
            "--page",
            "performance",
            "--stop-after",
            "2500",
        ]);
        assert!(opts.hidden);
        assert!(opts.test);
        assert!(!opts.smoke_test);
        assert_eq!(opts.identifier, "dev.argus.taskmanager.test.gate3");
        assert_eq!(opts.page, Some(Page::Performance));
        assert_eq!(opts.stop_after_ms, Some(2500));
    }

    #[test]
    fn defaults_when_no_flags_supplied() {
        let opts = Options::parse_from(Vec::<String>::new());
        assert!(!opts.hidden);
        assert!(!opts.test);
        assert!(!opts.smoke_test);
        assert!(!opts.identifier.is_empty());
        assert_eq!(opts.page, None);
        assert_eq!(opts.stop_after_ms, None);
    }
}
