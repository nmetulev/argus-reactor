//! Product icon catalog (Segoe Fluent Icons) and reduced-motion-aware icon motion metadata.

use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// One-shot icon motion classes matching `src-gpui/src/frontend/icon_motion.rs`.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconMotion {
    Spin,
    Swing,
    Nudge,
    Pop,
    Blink,
    Enter,
}

/// Segoe Fluent Icons glyph constants matching Argus product icons.
#[allow(dead_code)]
pub mod glyph {
    pub const PROCESSES: &str = "\u{E8FD}";
    pub const PERFORMANCE: &str = "\u{E9D9}";
    pub const SERVICES: &str = "\u{EA86}";
    pub const STARTUP: &str = "\u{E7E8}";
    pub const NETWORK: &str = "\u{E968}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const COMPONENTS: &str = "\u{F0E2}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const ABOUT: &str = "\u{E946}";

    pub const APPS: &str = "\u{F0E2}";
    pub const TREE: &str = "\u{E8D2}";
    pub const LIST: &str = "\u{E8FD}";
    pub const TREEMAP: &str = "\u{E80A}";

    pub const PIN: &str = "\u{E718}";
    pub const THEME: &str = "\u{E793}";
    pub const MORE: &str = "\u{E712}";
    pub const NAV_TOP: &str = "\u{E8A1}";
    pub const NAV_SIDE: &str = "\u{E8A0}";
    pub const SEARCH: &str = "\u{E721}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_FILLED: &str = "\u{E735}";
    pub const EYE: &str = "\u{E7B3}";
    pub const EYE_OFF: &str = "\u{ED1A}";
    pub const COLUMNS: &str = "\u{E8A9}";
    pub const PANEL_RIGHT: &str = "\u{E8A0}";
    pub const EXPAND_ALL: &str = "\u{E70D}";
    pub const COLLAPSE_ALL: &str = "\u{E70E}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const PAUSE: &str = "\u{E769}";
    pub const PLAY: &str = "\u{E768}";
    pub const END_TASK: &str = "\u{E711}";
    pub const RUN_TASK: &str = "\u{E756}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const COPY: &str = "\u{E8C8}";
    pub const EXPORT: &str = "\u{EDE1}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const NOTE: &str = "\u{E70B}";
    pub const INSPECT: &str = "\u{E773}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const CPU: &str = "\u{E950}";
    pub const MEMORY: &str = "\u{E964}";
    pub const DISK: &str = "\u{EDA2}";
    pub const GPU: &str = "\u{F211}";
    pub const STOP: &str = "\u{E71A}";
    pub const GLOBE: &str = "\u{E774}";
    pub const CODE: &str = "\u{E943}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const DATABASE: &str = "\u{E8F1}";
    pub const FILTER: &str = "\u{E71C}";
    pub const SYNC: &str = "\u{E895}";
    pub const TRANSFER: &str = "\u{E8AB}";
    pub const DESKTOP: &str = "\u{E7F4}";
    pub const TASKBAR: &str = "\u{E90C}";
    pub const GAUGE: &str = "\u{E9D2}";
    pub const EXTERNAL: &str = "\u{E8A7}";
    pub const BOOK: &str = "\u{E82D}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const HEART: &str = "\u{EB51}";
    pub const SCALE: &str = "\u{E740}";
    pub const FONT: &str = "\u{E8D2}";
    pub const ANIMATION: &str = "\u{E945}";
}

/// Returns `true` when Windows animations are disabled (reduced motion preference).
#[allow(dead_code)]
pub fn reduced_motion() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    ok && enabled == 0
}

#[allow(dead_code)]
pub fn motion_for(glyph_str: &str) -> Option<IconMotion> {
    if reduced_motion() {
        return None;
    }
    Some(match glyph_str {
        glyph::SETTINGS | glyph::REFRESH | glyph::HISTORY => IconMotion::Spin,
        glyph::PIN | glyph::THEME => IconMotion::Swing,
        glyph::EYE | glyph::EYE_OFF => IconMotion::Blink,
        glyph::EXPAND_ALL | glyph::COLLAPSE_ALL | glyph::RUN_TASK => IconMotion::Nudge,
        _ => IconMotion::Pop,
    })
}
