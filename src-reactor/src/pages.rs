//! Milestone 1 page views backed by real `argus_core::Snapshot` telemetry and `argus_core::i18n`.

use std::sync::Arc;

use argus_core::Snapshot;
use argus_view_logic::page::Page;
use windows_reactor::*;

use crate::i18n;
use crate::theme::{Palette, argb};

const MONO: &str = "Cascadia Mono";
const SANS: &str = "Segoe UI Variable Text";

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub fn format_uptime(uptime_ms: u64) -> String {
    let secs = uptime_ms / 1000;
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m {rem}s")
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}

#[allow(dead_code)]
pub fn build_page(
    page: Page,
    snapshot: Option<&Arc<Snapshot>>,
    _search_query: &str,
    pal: Palette,
    is_elevated: bool,
) -> View {
    match page {
        Page::Performance => build_performance_view(snapshot, pal),
        Page::About => build_about_view(snapshot, pal, is_elevated),
        other => build_milestone_page(other, snapshot, pal),
    }
}

fn build_performance_view(snapshot: Option<&Arc<Snapshot>>, pal: Palette) -> View {
    let Some(snap) = snapshot else {
        return centered_status(&i18n::t("shell.loadingProcesses"), pal);
    };

    let sys = &snap.system;
    let hw = &snap.hardware;
    let cpu_name = if hw.cpu.name.is_empty() {
        i18n::t("common.resource.cpu")
    } else {
        hw.cpu.name.clone()
    };

    let mut cards: Vec<View> = vec![
        metric_card(
            &i18n::t("common.resource.cpu"),
            &format!("{:.1}%", sys.cpu),
            &format!(
                "{cpu_name} · {} logical CPUs · Kernel {:.1}%",
                sys.logical_cpus, sys.cpu_kernel
            ),
            pal.cpu,
            pal,
        ),
        metric_card(
            &i18n::t("common.resource.memory"),
            &format!("{} / {}", format_bytes(sys.mem_used), format_bytes(sys.mem_total)),
            &format!(
                "Available {} · Cached {} · Commit {} / {}",
                format_bytes(sys.mem_available),
                format_bytes(sys.cached),
                format_bytes(sys.commit_used),
                format_bytes(sys.commit_limit)
            ),
            pal.mem,
            pal,
        ),
    ];

    for (i, disk) in hw.disks.iter().enumerate() {
        let active = disk
            .active
            .map(|a| format!("{a:.0}%"))
            .unwrap_or_else(|| "—".into());
        let read = disk.read.map(format_bytes).unwrap_or_else(|| "—".into());
        let write = disk.write.map(format_bytes).unwrap_or_else(|| "—".into());
        cards.push(metric_card(
            &format!("{} {i}", i18n::t("common.resource.disk")),
            &active,
            &format!("Read {read}/s · Write {write}/s"),
            pal.io,
            pal,
        ));
    }

    for (i, nic) in hw.nics.iter().enumerate() {
        cards.push(metric_card(
            &format!("{} {i}", i18n::t("common.resource.network")),
            &format!("↓ {}/s · ↑ {}/s", format_bytes(nic.rx), format_bytes(nic.tx)),
            "Live interface counters from argus-core",
            pal.net,
            pal,
        ));
    }

    for (i, gpu) in hw.gpus.iter().enumerate() {
        cards.push(metric_card(
            &format!("{} {i}", i18n::t("common.resource.gpu")),
            &format!("{:.1}%", gpu.util),
            &format!(
                "Dedicated {} · Shared {}",
                format_bytes(gpu.dedicated_used),
                format_bytes(gpu.shared_used)
            ),
            pal.gpu,
            pal,
        ));
    }

    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(20.0, 16.0, 20.0, 16.0))
                .content(StackPanel::new().spacing(12.0).children(cards)),
        )
        .into()
}

fn build_about_view(
    snapshot: Option<&Arc<Snapshot>>,
    pal: Palette,
    is_elevated: bool,
) -> View {
    let seq_text = snapshot
        .map(|s| format!("Live snapshot #{} ({} processes)", s.seq, s.processes.len()))
        .unwrap_or_else(|| "Waiting for first argus-app snapshot...".into());
    let locale_tag = i18n::current_locale().tag();
    let priv_text = if is_elevated {
        i18n::t("shell.elevation.admin")
    } else {
        i18n::t("shell.elevation.standard")
    };

    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(24.0, 20.0, 24.0, 20.0))
                .content(
                    StackPanel::new()
                        .spacing(12.0)
                        .children((
                            TextBlock::new()
                                .text(format!("Argus Reactor v{}", env!("CARGO_PKG_VERSION")))
                                .font_family(SANS)
                                .font_size(22.0)
                                .foreground(argb(pal.ink)),
                            TextBlock::new()
                                .text("WinUI 3 + windows-reactor frontend linked directly to unmodified argus-core, argus-app, argus-view-logic, argus-service, and locales.")
                                .font_family(SANS)
                                .font_size(13.0)
                                .foreground(argb(pal.ink2)),
                            metric_card(
                                "Runtime Status",
                                &seq_text,
                                &format!("Locale: {locale_tag} · Privilege: {priv_text} · Target arch: {}", std::env::consts::ARCH),
                                pal.accent,
                                pal,
                            ),
                        )),
                ),
        )
        .into()
}

fn build_milestone_page(page: Page, snapshot: Option<&Arc<Snapshot>>, pal: Palette) -> View {
    let title = i18n::page_title(page);
    let target_milestone = match page {
        Page::Services | Page::Startup | Page::Network => "Milestone 3",
        Page::History | Page::Settings => "Milestone 4",
        Page::Components => "Milestone 5",
        _ => "Milestone 2",
    };
    let live_info = snapshot
        .map(|s| {
            format!(
                "Live argus-app feed active: Snapshot #{} · {} processes · CPU {:.1}%",
                s.seq, s.processes.len(), s.system.cpu
            )
        })
        .unwrap_or_else(|| "Connecting to argus-app sampler...".into());

    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(24.0, 20.0, 24.0, 20.0))
                .content(
                    StackPanel::new()
                        .spacing(12.0)
                        .children((
                            TextBlock::new()
                                .text(title)
                                .font_family(SANS)
                                .font_size(22.0)
                                .foreground(argb(pal.ink)),
                            metric_card(
                                &format!("Scheduled for {target_milestone}"),
                                &live_info,
                                "Tracked in PARITY-CHECKLIST.md and parity-manifest.json for full src-gpui parity.",
                                pal.accent,
                                pal,
                            ),
                        )),
                ),
        )
        .into()
}

fn metric_card(title: &str, headline: &str, detail: &str, accent: u32, pal: Palette) -> View {
    Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(8.0)
        .padding(Thickness::new(16.0, 12.0, 16.0, 12.0))
        .content(
            StackPanel::new().spacing(4.0).children((
                TextBlock::new()
                    .text(title)
                    .font_family(SANS)
                    .font_size(12.0)
                    .foreground(argb(pal.ink2)),
                TextBlock::new()
                    .text(headline)
                    .font_family(MONO)
                    .font_size(18.0)
                    .foreground(argb(accent)),
                TextBlock::new()
                    .text(detail)
                    .font_family(SANS)
                    .font_size(12.0)
                    .foreground(argb(pal.ink3)),
            )),
        )
        .into()
}

fn centered_status(msg: &str, pal: Palette) -> View {
    Border::new()
        .padding(Thickness::new(24.0, 24.0, 24.0, 24.0))
        .content(
            TextBlock::new()
                .text(msg)
                .font_family(SANS)
                .font_size(13.0)
                .foreground(argb(pal.ink2))
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center),
        )
        .into()
}
