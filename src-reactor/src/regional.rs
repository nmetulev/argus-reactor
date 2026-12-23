//! Windows NLS-backed regional number and date-time formatting provider registered with
//! `argus_view_logic::regional`.

use argus_view_logic::regional::{NumberFormat, RegionalFormatProvider};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, LOCALE_SDECIMAL,
    LOCALE_SGROUPING, LOCALE_STHOUSAND, TIME_FORMAT_FLAGS,
};
use windows::core::PCWSTR;

pub fn init() {
    argus_view_logic::regional::set_provider(Win32RegionalProvider);
}

#[derive(Default)]
struct Win32RegionalProvider;

impl RegionalFormatProvider for Win32RegionalProvider {
    fn number_format(&self) -> NumberFormat {
        let info = |kind, fallback: &str| {
            let mut buffer = [0u16; 80];
            let size = unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut buffer)) };
            if size > 0 {
                String::from_utf16_lossy(&buffer[..size as usize - 1])
            } else {
                fallback.to_owned()
            }
        };
        NumberFormat {
            decimal: info(LOCALE_SDECIMAL, "."),
            separator: info(LOCALE_STHOUSAND, ","),
            groups: info(LOCALE_SGROUPING, "3;0")
                .split(';')
                .filter_map(|v| v.parse().ok())
                .collect(),
        }
    }

    fn format_date_time(&self, value: time::OffsetDateTime) -> Option<String> {
        let local = SYSTEMTIME {
            wYear: value.year() as u16,
            wMonth: value.month() as u16,
            wDay: value.day() as u16,
            wHour: value.hour() as u16,
            wMinute: value.minute() as u16,
            wSecond: value.second() as u16,
            ..Default::default()
        };
        let (mut date, mut clock) = ([0u16; 128], [0u16; 128]);
        let (d, t) = unsafe {
            (
                GetDateFormatEx(
                    PCWSTR::null(),
                    DATE_SHORTDATE,
                    Some(&local),
                    PCWSTR::null(),
                    Some(&mut date),
                    PCWSTR::null(),
                ),
                GetTimeFormatEx(
                    PCWSTR::null(),
                    TIME_FORMAT_FLAGS(0),
                    Some(&local),
                    PCWSTR::null(),
                    Some(&mut clock),
                ),
            )
        };
        (d > 0 && t > 0).then(|| {
            format!(
                "{} {}",
                String::from_utf16_lossy(&date[..d as usize - 1]),
                String::from_utf16_lossy(&clock[..t as usize - 1])
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_provider_formats_numbers() {
        init();
        let formatted = argus_view_logic::regional::numeric("12.34".into());
        assert!(!formatted.is_empty());
    }
}
