//! Desktop i18n wiring backed directly by `argus_view_logic::catalog` and `argus_core::i18n`.

use argus_core::i18n::{self, Locale, text_in};
use argus_view_logic::page::Page;

/// Register all 14 locales and 17 embedded desktop catalogs from `locales/`.
pub fn init() {
    argus_view_logic::catalog::register();
}

/// Look up a localized string by dotted key (e.g. `"shell.page.processes"`).
pub fn t(key: &str) -> String {
    i18n::text(key)
}

/// Look up a localized page title matching `Page::as_str()`.
pub fn page_title(page: Page) -> String {
    t(&format!("shell.page.{}", page.as_str()))
}

/// Return the currently active locale.
pub fn current_locale() -> Locale {
    i18n::locale()
}

/// Switch the active locale process-wide.
#[allow(dead_code)]
pub fn set_locale(locale: Locale) {
    i18n::set_locale(locale);
}

/// Whether the current locale uses right-to-left layout.
#[allow(dead_code)]
pub fn is_rtl() -> bool {
    matches!(current_locale(), Locale::ArSa | Locale::HeIl)
}

/// Extract every literal string passed to `i18n::t("...")` in a Rust source file.
pub fn extract_i18n_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let needle = "i18n::t(\"";
    let mut rest = source;
    while let Some(idx) = rest.find(needle) {
        let after = &rest[idx + needle.len()..];
        if let Some(end) = after.find('"') {
            let key = &after[..end];
            if !key.is_empty() && !key.contains('{') {
                keys.push(key.to_owned());
            }
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    keys
}

/// Verify that every `i18n::t("...")` key across all `src-reactor/src/*.rs` files and all
/// `Page::ALL` titles resolves to a real localized string (not equal to the raw key) in every
/// registered locale.
pub fn verify_all_keys() -> Result<usize, String> {
    let sources: &[(&str, &str)] = &[
        ("main.rs", include_str!("main.rs")),
        ("pages.rs", include_str!("pages.rs")),
        ("theme.rs", include_str!("theme.rs")),
        ("sampler_bridge.rs", include_str!("sampler_bridge.rs")),
        ("cli.rs", include_str!("cli.rs")),
        ("actions.rs", include_str!("actions.rs")),
        ("charts.rs", include_str!("charts.rs")),
        ("dialogs.rs", include_str!("dialogs.rs")),
        ("icons.rs", include_str!("icons.rs")),
        ("message.rs", include_str!("message.rs")),
        ("processes_state.rs", include_str!("processes_state.rs")),
        ("processes_ui.rs", include_str!("processes_ui.rs")),
        ("regional.rs", include_str!("regional.rs")),
        ("perf_charts.rs", include_str!("perf_charts.rs")),
        ("performance_ui.rs", include_str!("performance_ui.rs")),
        ("lists_ui.rs", include_str!("lists_ui.rs")),
        ("history_ui.rs", include_str!("history_ui.rs")),
        ("settings_ui.rs", include_str!("settings_ui.rs")),
        ("window_picker.rs", include_str!("window_picker.rs")),
        ("components_ui.rs", include_str!("components_ui.rs")),
        ("shell_monitors.rs", include_str!("shell_monitors.rs")),
        ("host_lifecycle.rs", include_str!("host_lifecycle.rs")),
        ("process_icons.rs", include_str!("process_icons.rs")),
        ("tiled_charts.rs", include_str!("tiled_charts.rs")),
    ];

    let mut keys = Vec::new();
    for page in Page::ALL {
        keys.push(("page", format!("shell.page.{}", page.as_str())));
    }
    for (file, src) in sources {
        for key in extract_i18n_keys(src) {
            keys.push((*file, key));
        }
    }

    for (file, key) in &keys {
        for locale in Locale::ALL {
            let resolved = text_in(locale, key);
            if resolved.is_empty() || resolved == *key {
                return Err(format!(
                    "Unresolved i18n key `{key}` (in {file}) for locale {}",
                    locale.tag()
                ));
            }
        }
    }
    Ok(keys.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_src_reactor_i18n_keys_resolve_in_all_locales() {
        init();
        let count = verify_all_keys().expect("every i18n::t() key in src-reactor must resolve");
        assert!(count >= 20, "expected at least 20 verified i18n keys, got {count}");
    }

    #[test]
    fn disk_scan_covers_every_rs_file_in_src_reactor() {
        init();
        let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut checked = 0usize;
        for entry in std::fs::read_dir(&src_dir).expect("read src-reactor/src") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            if path.file_name().and_then(|n| n.to_str()) == Some("i18n.rs") {
                continue;
            }
            let content = std::fs::read_to_string(&path).expect("read rs file");
            for key in extract_i18n_keys(&content) {
                for locale in [Locale::EnUs, Locale::ZhCn] {
                    let resolved = text_in(locale, &key);
                    assert!(
                        !resolved.is_empty() && resolved != key,
                        "Unresolved i18n key `{key}` in {} for {}",
                        path.display(),
                        locale.tag()
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 0, "expected to scan at least one i18n::t() call on disk");
    }
}
