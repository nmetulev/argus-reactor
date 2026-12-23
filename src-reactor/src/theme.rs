//! Theme tokens loaded directly from `resources/theme.json` + Windows OS accent integration.

use serde_json::Value;
use std::sync::OnceLock;
use windows::Win32::UI::Accessibility::{
    HCF_HIGHCONTRASTON, HIGHCONTRASTW, HIGHCONTRASTW_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows_canvas::ColorF;
use windows_reactor::{Color, WindowTheme};

const THEME_JSON: &str = include_str!("../../resources/theme.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn window_theme(self, high_contrast: bool) -> WindowTheme {
        if high_contrast {
            return WindowTheme::System;
        }
        match self {
            Self::Dark => WindowTheme::Dark,
            Self::Light => WindowTheme::Light,
        }
    }
}

/// Detects whether Windows High Contrast mode is currently active via `SPI_GETHIGHCONTRAST`.
pub fn is_high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && (hc.dwFlags & HCF_HIGHCONTRASTON) != HIGHCONTRASTW_FLAGS(0)
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub accent: u32,
    pub on_accent: u32,
    pub ink: u32,
    pub window_bg: u32,
    pub ink2: u32,
    pub ink3: u32,
    pub layer: u32,
    pub layer_strong: u32,
    pub hover: u32,
    pub hover_strong: u32,
    pub press: u32,
    pub stroke: u32,
    pub stroke_strong: u32,
    pub control: u32,
    pub control_hover: u32,
    pub control_checked: u32,
    pub flyout: u32,
    pub cpu: u32,
    pub cpu_e: u32,
    pub cpu_lp: u32,
    pub mem: u32,
    pub io: u32,
    pub net: u32,
    pub gpu: u32,
    pub npu: u32,
    pub bat: u32,
    pub temp: u32,
    pub danger: u32,
    pub on_danger: u32,
}

struct ParsedThemes {
    dark: Palette,
    light: Palette,
}

static THEMES: OnceLock<ParsedThemes> = OnceLock::new();

fn parsed_themes() -> &'static ParsedThemes {
    THEMES.get_or_init(|| {
        let root: Value =
            serde_json::from_str(THEME_JSON).expect("resources/theme.json must be valid JSON");
        let os_accent = argus_core::theme::accent_colors();
        let dark = parse_palette(&root["dark"], os_accent.as_ref().map(|a| a.light2.as_str()));
        let light = parse_palette(&root["light"], os_accent.as_ref().map(|a| a.accent.as_str()));
        ParsedThemes { dark, light }
    })
}

pub fn palette(mode: ThemeMode) -> Palette {
    let themes = parsed_themes();
    match mode {
        ThemeMode::Dark => themes.dark,
        ThemeMode::Light => themes.light,
    }
}

pub const fn argb(c: u32) -> Color {
    Color::argb(
        ((c >> 24) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    )
}

#[allow(dead_code)]
pub fn argb_to_colorf(c: u32) -> ColorF {
    let a = ((c >> 24) & 0xFF) as f32 / 255.0;
    let r = ((c >> 16) & 0xFF) as f32 / 255.0;
    let g = ((c >> 8) & 0xFF) as f32 / 255.0;
    let b = (c & 0xFF) as f32 / 255.0;
    ColorF::new(r, g, b, a)
}

fn parse_palette(section: &Value, accent_override: Option<&str>) -> Palette {
    let token = |name: &str| -> u32 {
        let raw = section[name]
            .as_str()
            .unwrap_or_else(|| panic!("missing theme token `{name}` in resources/theme.json"));
        parse_css_color(raw).unwrap_or_else(|| panic!("invalid color for `{name}`: {raw}"))
    };
    let accent = accent_override
        .and_then(parse_css_color)
        .unwrap_or_else(|| token("accent"));
    Palette {
        accent,
        on_accent: token("on-accent"),
        ink: token("ink"),
        window_bg: token("window-bg"),
        ink2: token("ink-2"),
        ink3: token("ink-3"),
        layer: token("layer"),
        layer_strong: token("layer-strong"),
        hover: token("hover"),
        hover_strong: token("hover-strong"),
        press: token("press"),
        stroke: token("stroke"),
        stroke_strong: token("stroke-strong"),
        control: token("control"),
        control_hover: token("control-hover"),
        control_checked: token("control-checked"),
        flyout: token("flyout"),
        cpu: token("cpu"),
        cpu_e: token("cpu-e"),
        cpu_lp: token("cpu-lp"),
        mem: token("mem"),
        io: token("io"),
        net: token("net"),
        gpu: token("gpu"),
        npu: token("npu"),
        bat: token("bat"),
        temp: token("temp"),
        danger: token("danger"),
        on_danger: token("on-danger"),
    }
}

/// Parses `#rrggbb` and `rgb(r g b / a)` tokens from `resources/theme.json` into `0xAARRGGBB`.
pub fn parse_css_color(input: &str) -> Option<u32> {
    let s = input.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            return Some(0xFF00_0000 | rgb);
        }
        if hex.len() == 8 {
            let rgba = u32::from_str_radix(hex, 16).ok()?;
            let a = rgba & 0xFF;
            let rgb = rgba >> 8;
            return Some((a << 24) | rgb);
        }
        return None;
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let (rgb_part, alpha_part) = match inner.split_once('/') {
            Some((l, r)) => (l.trim(), Some(r.trim())),
            None => (inner.trim(), None),
        };
        let mut nums = rgb_part.split_whitespace();
        let r: u8 = nums.next()?.parse().ok()?;
        let g: u8 = nums.next()?.parse().ok()?;
        let b: u8 = nums.next()?.parse().ok()?;
        let a: u8 = match alpha_part {
            Some(alpha_str) => {
                let f: f32 = alpha_str.parse().ok()?;
                (f.clamp(0.0, 1.0) * 255.0).round() as u8
            }
            None => 255,
        };
        return Some(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_theme_json_tokens_for_light_and_dark() {
        let dark = palette(ThemeMode::Dark);
        let light = palette(ThemeMode::Light);
        assert_ne!(dark.window_bg, light.window_bg);
        assert_ne!(dark.ink, light.ink);
        assert_eq!(dark.window_bg, 0xFF20_2020);
        assert_eq!(light.window_bg, 0xFFF3_F3F3);
    }

    #[test]
    fn parses_hex_and_css_rgb_alpha() {
        assert_eq!(parse_css_color("#0067c0"), Some(0xFF00_67C0));
        assert_eq!(parse_css_color("rgb(255 255 255 / 0.5)"), Some(0x80FF_FFFF));
    }
}
