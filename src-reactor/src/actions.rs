//! Real process, window, clipboard, and export actions backed by `argus-core` and `argus-app`.

use std::path::PathBuf;

use argus_app::tasks::{TaskIdentity, TaskOptions};
use argus_core::actions::{self, Priority};
use argus_core::app_windows::{self, WindowAction};
use argus_core::identity::ProcessBirthMs;
use argus_core::inspector::{self, Kind as InspectKind, Report as InspectReport, Request};
use argus_core::process::{CpuSets, IoPriority, MemoryPriority};
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Debug)]
pub struct ProcessTarget {
    pub pid: u32,
    pub create_time: ProcessBirthMs,
    pub name: String,
    pub path: Option<String>,
}

pub fn end_processes(targets: &[ProcessTarget]) -> Result<usize, String> {
    let mut ended = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::terminate(t.pid, t.create_time, false) {
            Ok(()) => ended += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ended > 0 || last_err.is_none() {
        Ok(ended)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn end_process_tree(target: &ProcessTarget) -> Result<usize, String> {
    let report = actions::terminate_tree_with(
        target.pid,
        target.create_time,
        |pid, birth| actions::terminate(pid, birth, false),
        |err| {
            let gone = matches!(err, actions::ActionError::NotFound);
            let denied = matches!(err, actions::ActionError::AccessDenied);
            (gone, denied)
        },
    )
    .map_err(|e| format!("{} (PID {}): {e:?}", target.name, target.pid))?;
    Ok(report.terminated as usize)
}

pub fn set_priority(targets: &[ProcessTarget], priority: Priority) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_priority(t.pid, t.create_time, priority) {
            Ok(_) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn set_io_priority(targets: &[ProcessTarget], priority: IoPriority) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_io_priority(t.pid, t.create_time, priority) {
            Ok(_) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn set_memory_priority(
    targets: &[ProcessTarget],
    priority: MemoryPriority,
) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_memory_priority(t.pid, t.create_time, priority) {
            Ok(_) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn set_cpu_sets(targets: &[ProcessTarget], sets: CpuSets) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_cpu_sets(t.pid, t.create_time, sets) {
            Ok(_) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn set_efficiency_mode(targets: &[ProcessTarget], on: bool) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_efficiency_mode(t.pid, t.create_time, on) {
            Ok(()) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn set_suspended(targets: &[ProcessTarget], suspend: bool) -> Result<usize, String> {
    let mut ok = 0usize;
    let mut last_err = None;
    for t in targets {
        match actions::set_suspended(t.pid, t.create_time, suspend) {
            Ok(()) => ok += 1,
            Err(e) => last_err = Some(format!("{} (PID {}): {e:?}", t.name, t.pid)),
        }
    }
    if ok > 0 || last_err.is_none() {
        Ok(ok)
    } else {
        Err(last_err.unwrap_or_default())
    }
}

pub fn create_dump(target: &ProcessTarget) -> Result<PathBuf, String> {
    argus_core::dump::create(target.pid, target.create_time)
        .map_err(|e| format!("{} (PID {}): {e:?}", target.name, target.pid))
}

pub fn attach_debugger(target: &ProcessTarget) -> Result<(), String> {
    argus_core::debugger::attach(target.pid, target.create_time)
        .map_err(|e| format!("{} (PID {}): {e:?}", target.name, target.pid))
}

pub fn control_window(
    pid: u32,
    create_time: ProcessBirthMs,
    handle: Option<isize>,
    action: WindowAction,
) -> Result<(), String> {
    let hwnd = handle.or_else(|| app_windows::window(pid).map(|w| w.handle));
    let Some(hwnd) = hwnd else {
        return Err("No window found for process".into());
    };
    app_windows::control(pid, create_time, Some(hwnd), action).map_err(|e| format!("{e:?}"))
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    argus_app::reveal::reveal(path).map_err(|e| e.to_string())
}

pub fn run_new_task(command: String, admin: bool, all_privileges: bool) -> Result<(), String> {
    let identity = if admin {
        TaskIdentity::Administrator
    } else {
        TaskIdentity::Standard
    };
    let opts = TaskOptions {
        command,
        identity,
        all_privileges,
        ..Default::default()
    };
    argus_app::tasks::launch_with(0, opts).map_err(|e| format!("{:?} (code {})", e.kind, e.code))
}

pub fn restart_explorer(pid: u32, create_time: ProcessBirthMs) -> Result<(), String> {
    argus_app::commands::restart_explorer(pid, create_time.0).map_err(|e| format!("{e:?}"))
}

pub fn sign_out_user(user: &str, session_ids: &[u32]) -> Result<(), String> {
    argus_core::sessions::sign_out(user, "", session_ids).map_err(|e| format!("{e:?}"))
}

pub fn inspect_process(pid: u32, create_time: ProcessBirthMs, kind: InspectKind) -> InspectReport {
    let req = Request {
        pid,
        create_time,
        kind,
    };
    let mut entries = Vec::new();
    let mut incomplete = false;
    let mut error = None;
    let _ = inspector::scan(req, |event| {
        match event {
            inspector::Event::Entry(e) | inspector::Event::Resolved(e) => {
                if entries.len() < 500 {
                    entries.push(e);
                } else {
                    incomplete = true;
                    return false;
                }
            }
            inspector::Event::Partial => incomplete = true,
            inspector::Event::Error(e) => error = Some(e),
            inspector::Event::Progress(_) | inspector::Event::Done => {}
        }
        true
    });
    InspectReport {
        request: req,
        entries,
        error,
        incomplete,
    }
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        OpenClipboard(None).map_err(|e| e.to_string())?;
        let _ = EmptyClipboard();
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| {
            let _ = CloseClipboard();
            e.to_string()
        })?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        let res = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)));
        let _ = CloseClipboard();
        res.map(|_| ()).map_err(|e| e.to_string())
    }
}

pub fn export_csv_file(headers: &[String], rows: &[Vec<String>]) -> Result<PathBuf, String> {
    let dir = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join("Desktop"))
        .filter(|p| p.exists())
        .unwrap_or_else(std::env::temp_dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("argus-processes-{ts}.csv"));
    let mut out = String::from("\u{FEFF}");
    let escape = |cell: &str| {
        if cell.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_owned()
        }
    };
    out.push_str(&headers.iter().map(|h| escape(h)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for row in rows {
        out.push_str(&row.iter().map(|c| escape(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
}
