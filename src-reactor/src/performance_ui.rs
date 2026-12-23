//! Upgraded Performance page matching `src-gpui`:
//! - Left Device Rail: title + subtitle on left, crisp resource-bordered 60fps mini sparkline on right,
//!   selected accent pill on left edge.
//! - Clean `Overview | Details` segmented control beside the device title (no duplicate "Overall" button!).
//! - 60fps smooth sliding-window Bezier charts with dashed Kernel time in the same primary color,
//!   right-aligned ceiling (`100%`), bottom time axis (`60 seconds` / `0`), legend, and hover tooltip.
//! - GPUI's clean 2-column layout: borderless large KPI figures on the left + clean key-value
//!   hardware specs table on the right.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_view_logic::model::{SeriesKey, Timeline};
use argus_view_logic::units::{ByteUnit, ByteUnitExt};
use argus_view_logic::views::{CpuMode, DevicePage};
use windows_canvas::Invalidator;
use windows_reactor::*;

use crate::i18n;
use crate::message::Message;
use crate::pages::{format_bytes, format_thousands, format_uptime};
use crate::perf_charts::{self, CoreTile, DEFAULT_SPAN_MS, GlideClock, RailSparklineItem};
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfDevice {
    Cpu,
    Memory,
    Disk(usize),
    Network(usize),
    Gpu(usize),
    Npu(usize),
    Battery(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoreFilter {
    #[default]
    All,
    Performance,
    Efficient,
    LowPower,
}

pub struct PerformanceState {
    pub selected: PerfDevice,
    pub subpage: DevicePage,
    pub cpu_mode: CpuMode,
    pub core_filter: CoreFilter,
    pub show_kernel_time: bool,
}

impl Default for PerformanceState {
    fn default() -> Self {
        Self {
            selected: PerfDevice::Cpu,
            subpage: DevicePage::Overview,
            cpu_mode: CpuMode::Overall,
            core_filter: CoreFilter::All,
            show_kernel_time: true,
        }
    }
}

fn series_pts(timeline: &Timeline, key: &SeriesKey) -> Vec<(f64, Option<f64>)> {
    timeline.points(key).unwrap_or_default()
}

pub fn build_performance_page<C: Component<Message = Message>>(
    state: &PerformanceState,
    snapshot: Option<&Arc<Snapshot>>,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(snap) = snapshot else {
        return Border::new()
            .padding(Thickness::new(24.0, 24.0, 24.0, 24.0))
            .content(
                TextBlock::new()
                    .text(i18n::t("shell.loadingProcesses"))
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2))
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center),
            )
            .into();
    };

    let rail = build_device_rail(state, snap, timeline, invalidator, clock.clone(), unit, pal, cx);
    let detail = build_device_content(state, snap, timeline, invalidator, clock, unit, pal, cx);

    Grid::new()
        .columns([GridLength::Pixel(248.0), GridLength::STAR])
        .children((
            Border::new()
                .grid_column(0)
                .background(argb(pal.layer))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 1.0, 0.0))
                .content(rail),
            Border::new().grid_column(1).content(detail),
        ))
        .into()
}

const RAIL_ROW_HEIGHT: f64 = 48.0;
const RAIL_ROW_GAP: f64 = 4.0;
const RAIL_ROW_STRIDE: f64 = RAIL_ROW_HEIGHT + RAIL_ROW_GAP;

struct RailEntry {
    device: PerfDevice,
    selected: bool,
    title: String,
    subtitle: String,
    sparkline: RailSparklineItem,
}

fn rail_button<C: Component<Message = Message>>(
    entry: &RailEntry,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let bg = if entry.selected {
        pal.control_checked
    } else {
        0x0000_0000
    };
    let uia_name = format!("{} — {}", entry.title, entry.subtitle);
    Border::new()
        .height(RAIL_ROW_HEIGHT)
        .background(argb(bg))
        .corner_radius(6.0)
        .content(
            Button::new()
                .automation_name(uia_name)
                .style(ButtonStyle::Subtle)
                .height(RAIL_ROW_HEIGHT)
                .padding(Thickness::new(6.0, 4.0, 6.0, 4.0))
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .content(
                    Grid::new()
                        .columns([GridLength::Pixel(3.0), GridLength::STAR])
                        .column_spacing(8.0)
                        .children((
                            Border::new()
                                .grid_column(0)
                                .width(3.0)
                                .height(24.0)
                                .corner_radius(1.5)
                                .vertical_alignment(VerticalAlignment::Center)
                                .background(argb(if entry.selected {
                                    entry.sparkline.color
                                } else {
                                    0x0000_0000
                                })),
                            StackPanel::new()
                                .grid_column(1)
                                .spacing(2.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .children((
                                    TextBlock::new()
                                        .text(entry.title.clone())
                                        .font_family(SANS)
                                        .font_size(12.5)
                                        .text_trimming(TextTrimming::CharacterEllipsis)
                                        .foreground(argb(pal.ink)),
                                    TextBlock::new()
                                        .text(entry.subtitle.clone())
                                        .font_family(MONO)
                                        .font_size(11.0)
                                        .text_trimming(TextTrimming::CharacterEllipsis)
                                        .foreground(argb(pal.ink2)),
                                )),
                        )),
                )
                .on_click(cx.message(Message::SelectPerfDevice(entry.device))),
        )
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_device_rail<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let sys = &snap.system;
    let hw = &snap.hardware;
    let mut entries: Vec<RailEntry> = Vec::new();

    let cpu_sub = if let Some(mhz) = hw.cpu_mhz {
        format!("{:.0}% · {:.2} GHz", sys.cpu, mhz as f64 / 1000.0)
    } else {
        format!("{:.1}%", sys.cpu)
    };
    entries.push(RailEntry {
        device: PerfDevice::Cpu,
        selected: state.selected == PerfDevice::Cpu,
        title: i18n::t("common.resource.cpu"),
        subtitle: cpu_sub,
        sparkline: RailSparklineItem {
            points: series_pts(timeline, &SeriesKey::SystemCpu),
            max_val: 100.0,
            color: pal.cpu,
            selected: state.selected == PerfDevice::Cpu,
        },
    });

    let mem_pct = if sys.mem_total > 0 {
        (sys.mem_used as f64 / sys.mem_total as f64) * 100.0
    } else {
        0.0
    };
    entries.push(RailEntry {
        device: PerfDevice::Memory,
        selected: state.selected == PerfDevice::Memory,
        title: i18n::t("common.resource.memory"),
        subtitle: format!("{} ({:.0}%)", unit.memory(sys.mem_used as f64), mem_pct),
        sparkline: RailSparklineItem {
            points: series_pts(timeline, &SeriesKey::SystemMemUsed),
            max_val: (sys.mem_total as f64).max(1.0),
            color: pal.mem,
            selected: state.selected == PerfDevice::Memory,
        },
    });

    for (i, disk) in hw.disks.iter().enumerate() {
        let active = disk
            .active
            .map(|a| format!("{a:.0}%"))
            .unwrap_or_else(|| "—".into());
        let selected = state.selected == PerfDevice::Disk(i);
        entries.push(RailEntry {
            device: PerfDevice::Disk(i),
            selected,
            title: format!("{} {}", i18n::t("common.resource.disk"), disk.info.index),
            subtitle: active,
            sparkline: RailSparklineItem {
                points: series_pts(timeline, &SeriesKey::DiskActive(disk.info.index)),
                max_val: 100.0,
                color: pal.io,
                selected,
            },
        });
    }

    for (i, nic) in hw.nics.iter().enumerate() {
        let rx_pts = series_pts(timeline, &SeriesKey::NicRx(nic.info.id.clone()));
        let max_v = rx_pts
            .iter()
            .filter_map(|(_, v)| *v)
            .fold(1024.0 * 1024.0, f64::max);
        let selected = state.selected == PerfDevice::Network(i);
        entries.push(RailEntry {
            device: PerfDevice::Network(i),
            selected,
            title: format!("{} {i}", i18n::t("common.resource.network")),
            subtitle: format!("↓ {}", unit.rate(nic.rx as f64)),
            sparkline: RailSparklineItem {
                points: rx_pts,
                max_val: max_v,
                color: pal.net,
                selected,
            },
        });
    }

    for (i, gpu) in hw.gpus.iter().enumerate() {
        let selected = state.selected == PerfDevice::Gpu(i);
        entries.push(RailEntry {
            device: PerfDevice::Gpu(i),
            selected,
            title: format!("{} {i}", i18n::t("common.resource.gpu")),
            subtitle: format!("{:.0}%", gpu.util),
            sparkline: RailSparklineItem {
                points: series_pts(timeline, &SeriesKey::GpuUtil(gpu.info.id.clone())),
                max_val: 100.0,
                color: pal.gpu,
                selected,
            },
        });
    }

    for (i, npu) in hw.npus.iter().enumerate() {
        let util_str = npu
            .util
            .map(|u| format!("{u:.0}%"))
            .unwrap_or_else(|| "—".into());
        let selected = state.selected == PerfDevice::Npu(i);
        entries.push(RailEntry {
            device: PerfDevice::Npu(i),
            selected,
            title: format!("{} {i}", i18n::t("common.resource.npu")),
            subtitle: util_str,
            sparkline: RailSparklineItem {
                points: series_pts(timeline, &SeriesKey::NpuUtil(npu.id.clone())),
                max_val: 100.0,
                color: pal.npu,
                selected,
            },
        });
    }

    for (i, bat) in hw.batteries.iter().enumerate() {
        let pct = format!("{:.0}%", bat.percent);
        let selected = state.selected == PerfDevice::Battery(i);
        entries.push(RailEntry {
            device: PerfDevice::Battery(i),
            selected,
            title: i18n::t("performance.battery.title"),
            subtitle: pct,
            sparkline: RailSparklineItem {
                points: vec![
                    (0.0, Some(bat.percent as f64)),
                    (1000.0, Some(bat.percent as f64)),
                ],
                max_val: 100.0,
                color: pal.bat,
                selected,
            },
        });
    }

    let buttons: Vec<View> = entries
        .iter()
        .map(|e| rail_button(e, pal, cx))
        .collect();
    let devices: Rc<Vec<PerfDevice>> = Rc::new(entries.iter().map(|e| e.device).collect());
    let spark_items: Vec<RailSparklineItem> = entries.into_iter().map(|e| e.sparkline).collect();
    let total_h = (spark_items.len() as f64 * RAIL_ROW_STRIDE).max(RAIL_ROW_STRIDE);

    let sender = cx.sender();
    let spark_col = Border::new()
        .grid_column(1)
        .width(58.0)
        .height(total_h)
        .vertical_alignment(VerticalAlignment::Top)
        .on_pointer_pressed(move |info: PointerEventInfo| {
            let idx = (info.y.max(0.0) / RAIL_ROW_STRIDE) as usize;
            if let Some(&dev) = devices.get(idx) {
                let _ = sender.send(Message::SelectPerfDevice(dev));
            }
        })
        .content(perf_charts::rail_sparklines_canvas(
            invalidator,
            clock,
            spark_items,
            RAIL_ROW_STRIDE as f32,
            34.0,
            pal,
        ));

    ScrollViewer::new()
        .content(
            Grid::new()
                .margin(Thickness::new(8.0, 6.0, 8.0, 6.0))
                .columns([GridLength::STAR, GridLength::Pixel(58.0)])
                .column_spacing(6.0)
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .spacing(RAIL_ROW_GAP)
                        .children(buttons),
                    spark_col,
                )),
        )
        .into()
}

/// Restrained dark/light surface pill button matching GPUI's calm segmented styling.
fn subtle_pill(label: String, active: bool, pal: Palette, on_click: Callback<()>) -> View {
    Border::new()
        .background(argb(if active { pal.control_checked } else { 0 }))
        .border_brush(argb(if active { pal.stroke_strong } else { 0 }))
        .border_thickness(if active { 1.0 } else { 0.0 })
        .corner_radius(5.0)
        .content(
            Button::new()
                .automation_name(label.clone())
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
                .content(
                    TextBlock::new()
                        .text(label)
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(if active { pal.ink } else { pal.ink2 })),
                )
                .on_click(on_click),
        )
        .into()
}

/// Clean GPUI-style device header: Title + `Overview | Details` segmented pill on left,
/// model name + view toggles on right (zero duplicate buttons!).
fn build_device_header<C: Component<Message = Message>>(
    title: String,
    subtitle: String,
    subpage: DevicePage,
    right_controls: Vec<View>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let overview_lbl = i18n::t("performance.cpu.page.overview");
    let details_lbl = i18n::t("performance.cpu.page.details");

    let segmented = Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(6.0)
        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(2.0)
                .children((
                    subtle_pill(
                        overview_lbl,
                        subpage == DevicePage::Overview,
                        pal,
                        cx.message(Message::SetPerfSubpage(DevicePage::Overview)),
                    ),
                    subtle_pill(
                        details_lbl,
                        subpage == DevicePage::Details,
                        pal,
                        cx.message(Message::SetPerfSubpage(DevicePage::Details)),
                    ),
                )),
        );

    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((
            StackPanel::new().grid_column(0).spacing(4.0).children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(title)
                            .font_family(SANS)
                            .font_size(24.0)
                            .foreground(argb(pal.ink)),
                        segmented,
                    )),
                TextBlock::new()
                    .text(subtitle)
                    .font_family(SANS)
                    .font_size(12.5)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .foreground(argb(pal.ink2)),
            )),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .vertical_alignment(VerticalAlignment::Center)
                .children(right_controls),
        ))
        .into()
}

/// GPUI's clean 2-column Performance stats layout:
/// - Left: borderless large KPI figures (e.g., Utilization 20%, Speed 3.71 GHz, Processes, Threads...)
/// - Right: clean key-value hardware specifications table with hairline dividers.
fn build_two_column_stats(
    kpis: Vec<(String, String)>,
    specs: Vec<(String, String)>,
    pal: Palette,
) -> View {
    let mut kpi_rows: Vec<View> = Vec::new();
    for chunk in kpis.chunks(3) {
        let cols: Vec<View> = chunk
            .iter()
            .enumerate()
            .map(|(idx, (k, v))| {
                StackPanel::new()
                    .grid_column(idx as i32)
                    .spacing(2.0)
                    .children((
                        TextBlock::new()
                            .text(k.clone())
                            .font_family(SANS)
                            .font_size(11.5)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .foreground(argb(pal.ink3)),
                        TextBlock::new()
                            .text(v.clone())
                            .font_family(MONO)
                            .font_size(18.0)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .foreground(argb(pal.ink)),
                    ))
                    .into()
            })
            .collect();
        kpi_rows.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::STAR, GridLength::STAR])
                .column_spacing(14.0)
                .children(cols)
                .into(),
        );
    }

    let spec_rows: Vec<View> = specs
        .into_iter()
        .map(|(k, v)| {
            Border::new()
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(0.0, 5.0, 0.0, 5.0))
                .content(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .column_spacing(12.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(k)
                                .font_family(SANS)
                                .font_size(12.0)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(pal.ink3)),
                            TextBlock::new()
                                .grid_column(1)
                                .text(v)
                                .font_family(MONO)
                                .font_size(12.0)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(pal.ink)),
                        )),
                )
                .into()
        })
        .collect();

    Grid::new()
        .columns([GridLength::STAR, GridLength::Pixel(310.0)])
        .column_spacing(28.0)
        .children((
            StackPanel::new()
                .grid_column(0)
                .spacing(14.0)
                .children(kpi_rows),
            StackPanel::new()
                .grid_column(1)
                .spacing(2.0)
                .children(spec_rows),
        ))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_device_content<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let content: View = match state.selected {
        PerfDevice::Cpu => build_cpu_view(state, snap, timeline, invalidator, clock, pal, cx),
        PerfDevice::Memory => {
            build_memory_view(state, snap, timeline, invalidator, clock, unit, pal, cx)
        }
        PerfDevice::Disk(idx) => {
            build_disk_view(state, snap, timeline, invalidator, clock, idx, unit, pal, cx)
        }
        PerfDevice::Network(idx) => {
            build_network_view(state, snap, timeline, invalidator, clock, idx, unit, pal, cx)
        }
        PerfDevice::Gpu(idx) => {
            build_gpu_view(state, snap, timeline, invalidator, clock, idx, unit, pal, cx)
        }
        PerfDevice::Npu(idx) => {
            build_npu_view(state, snap, timeline, invalidator, clock, idx, pal, cx)
        }
        PerfDevice::Battery(idx) => build_battery_view(state, snap, idx, pal, cx),
    };
    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(22.0, 14.0, 22.0, 18.0))
                .content(content),
        )
        .into()
}

fn build_cpu_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let sys = &snap.system;
    let hw = &snap.hardware;
    let cpu = &hw.cpu;

    let mut right: Vec<View> = vec![
        Border::new()
            .background(argb(pal.layer_strong))
            .border_brush(argb(pal.stroke))
            .border_thickness(1.0)
            .corner_radius(6.0)
            .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(2.0)
                    .children((
                        subtle_pill(
                            i18n::t("performance.cpu.overall"),
                            state.cpu_mode == CpuMode::Overall,
                            pal,
                            cx.message(Message::SetCpuMode(CpuMode::Overall)),
                        ),
                        subtle_pill(
                            i18n::t("performance.cpu.logical"),
                            state.cpu_mode == CpuMode::Logical,
                            pal,
                            cx.message(Message::SetCpuMode(CpuMode::Logical)),
                        ),
                    )),
            )
            .into(),
        subtle_pill(
            i18n::t("performance.cpu.kernelTime"),
            state.show_kernel_time,
            pal,
            cx.message(Message::ToggleKernelTime),
        ),
    ];

    if state.cpu_mode == CpuMode::Logical {
        for (filter, key) in [
            (CoreFilter::All, "performance.cpu.filterAll"),
            (CoreFilter::Performance, "performance.cpu.coreKind.p"),
            (CoreFilter::Efficient, "performance.cpu.coreKind.e"),
            (CoreFilter::LowPower, "performance.cpu.coreKind.lp"),
        ] {
            let lbl = i18n::t(key);
            right.push(subtle_pill(
                lbl,
                state.core_filter == filter,
                pal,
                cx.message(Message::SetCoreFilter(filter)),
            ));
        }
    }

    let header = build_device_header(
        i18n::t("common.resource.cpu"),
        cpu.name.clone(),
        state.subpage,
        right,
        pal,
        cx,
    );

    let cpu_menu = Menu::new(
        [
            MenuItem::item("overall", i18n::t("performance.cpu.view.overall")),
            MenuItem::item("logical", i18n::t("performance.cpu.view.logical")),
            MenuItem::separator("c-sep"),
            MenuItem::item("kernel", i18n::t("performance.cpu.showKernelTime")),
        ],
        cx.callback(|k: Key| Message::CpuGraphMenuAction(k.as_str().unwrap_or("").to_owned())),
    );

    let chart: View = if state.cpu_mode == CpuMode::Logical {
        let mut tiles = Vec::new();
        for (idx, val) in sys.cores.iter().enumerate() {
            let eff = cpu
                .threads
                .get(idx)
                .map(|t| {
                    if t.low_power {
                        2u8
                    } else if t.efficient {
                        1u8
                    } else {
                        0u8
                    }
                })
                .unwrap_or(0);
            let keep = match state.core_filter {
                CoreFilter::All => true,
                CoreFilter::Performance => eff == 0,
                CoreFilter::Efficient => eff == 1,
                CoreFilter::LowPower => eff >= 2,
            };
            if !keep {
                continue;
            }
            let color = match eff {
                0 => pal.cpu,
                1 => pal.cpu_e,
                _ => pal.cpu_lp,
            };
            let series = series_pts(timeline, &SeriesKey::CoreCpu(idx));
            let pct = val.unwrap_or(0.0);
            tiles.push(CoreTile {
                label: format!("CPU {idx} · {pct:.0}%"),
                series,
                color,
            });
        }
        Border::new()
            .height(290.0)
            .content(perf_charts::logical_cores_canvas(invalidator, clock, tiles, pal))
            .menu(cpu_menu)
    } else {
        let primary = series_pts(timeline, &SeriesKey::SystemCpu);
        let secondary = state
            .show_kernel_time
            .then(|| series_pts(timeline, &SeriesKey::SystemCpuKernel));
        Border::new()
            .height(256.0)
            .content(perf_charts::timed_line_chart_canvas(
                invalidator,
                clock,
                i18n::t("performance.cpu.utilizationChart"),
                "100%".into(),
                None,
                "60 s".into(),
                "0".into(),
                Some(i18n::t("performance.cpu.total")),
                state
                    .show_kernel_time
                    .then(|| i18n::t("performance.cpu.kernelTime")),
                primary,
                secondary,
                DEFAULT_SPAN_MS,
                100.0,
                pal.cpu,
                pal.cpu, // dashed line in the SAME primary accent color!
                true,
                "%",
                pal,
            ))
            .menu(cpu_menu)
    };

    let kpis = vec![
        (
            i18n::t("performance.cpu.utilization"),
            format!("{:.1}%", sys.cpu),
        ),
        (
            i18n::t("performance.cpu.speed"),
            hw.cpu_mhz
                .map(|m| format!("{:.2} GHz", m as f64 / 1000.0))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("common.resource.temperature"),
            hw.cpu_sensors
                .as_ref()
                .and_then(|s| s.package_celsius.or(s.control_celsius))
                .map(|t| format!("{t:.0} °C"))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("shell.page.processes"),
            format_thousands(sys.process_count as u64),
        ),
        (
            i18n::t("shell.status.threads"),
            format_thousands(sys.thread_count as u64),
        ),
        (
            i18n::t("shell.status.handles"),
            format_thousands(sys.handle_count as u64),
        ),
        (
            i18n::t("performance.cpu.uptime"),
            format_uptime(sys.uptime_ms),
        ),
        (
            i18n::t("performance.cpu.kernelTime"),
            format!("{:.1}%", sys.cpu_kernel),
        ),
        (
            i18n::t("performance.cpu.power"),
            hw.power
                .package
                .map(|w| format!("{w:.1} W"))
                .unwrap_or_else(|| "—".into()),
        ),
    ];

    let cache_lbl = |lvl: u8| i18n::t("performance.cpu.cache").replace("{level}", &lvl.to_string());
    let mut specs = vec![
        (
            i18n::t("performance.cpu.baseSpeed"),
            format!("{:.2} GHz", cpu.base_mhz as f64 / 1000.0),
        ),
        (i18n::t("performance.cpu.sockets"), cpu.sockets.to_string()),
        (i18n::t("performance.cpu.cores"), cpu.cores.to_string()),
        (
            i18n::t("performance.cpu.logicalProcessors"),
            sys.logical_cpus.to_string(),
        ),
        (
            i18n::t("performance.cpu.virtualization"),
            if cpu.virtualization {
                i18n::t("common.enabled")
            } else {
                i18n::t("performance.cpu.notEnabled")
            },
        ),
    ];
    if cpu.l1 > 0 {
        specs.push((cache_lbl(1), format_bytes(cpu.l1)));
    }
    if cpu.l2 > 0 {
        specs.push((cache_lbl(2), format_bytes(cpu.l2)));
    }
    if cpu.l3 > 0 {
        specs.push((cache_lbl(3), format_bytes(cpu.l3)));
    }
    specs.push((i18n::t("performance.cpu.vendor"), cpu.vendor.clone()));
    if state.subpage == DevicePage::Details {
        specs.push((
            i18n::t("performance.cpu.identity"),
            format!("F{} M{} S{}", cpu.family, cpu.model, cpu.stepping),
        ));
        specs.push((
            i18n::t("performance.cpu.microcode"),
            cpu.microcode
                .map(|m| format!("0x{m:X}"))
                .unwrap_or_else(|| "—".into()),
        ));
    }

    StackPanel::new()
        .spacing(16.0)
        .children((header, chart, build_two_column_stats(kpis, specs, pal)))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_memory_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let sys = &snap.system;
    let mem = &snap.hardware.memory;
    let header = build_device_header(
        i18n::t("common.resource.memory"),
        unit.memory(sys.mem_total as f64),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );

    let chart = Border::new()
        .height(236.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock,
            i18n::t("performance.memory.usage"),
            unit.memory(sys.mem_total as f64),
            None,
            "60 s".into(),
            "0".into(),
            None,
            None,
            series_pts(timeline, &SeriesKey::SystemMemUsed),
            None,
            DEFAULT_SPAN_MS,
            (sys.mem_total as f64).max(1.0),
            pal.mem,
            pal.mem,
            false,
            " B",
            pal,
        ));

    let (modified, standby, free) = if let Some(ref lists) = sys.memory_lists {
        (lists.modified, lists.standby, lists.free)
    } else {
        (0, sys.cached, sys.mem_available.saturating_sub(sys.cached))
    };
    let comp_bar = Border::new()
        .height(20.0)
        .content(perf_charts::memory_composition_bar(
            sys.mem_used,
            modified,
            standby,
            free,
            pal,
        ));

    let kpis = vec![
        (
            i18n::t("performance.memory.inUseCompressed"),
            unit.memory(sys.mem_used as f64),
        ),
        (
            i18n::t("performance.memory.committed"),
            format!(
                "{} / {}",
                unit.memory(sys.commit_used as f64),
                unit.memory(sys.commit_limit as f64)
            ),
        ),
        (
            i18n::t("shell.status.cached"),
            unit.memory(sys.cached as f64),
        ),
        (
            i18n::t("performance.memory.pagedPool"),
            unit.memory(sys.kernel_paged as f64),
        ),
        (
            i18n::t("performance.memory.nonPagedPool"),
            unit.memory(sys.kernel_nonpaged as f64),
        ),
    ];

    let mut specs = vec![(
        i18n::t("performance.memory.slotsUsed"),
        format!(
            "{} / {}",
            mem.slots.len(),
            if mem.slots_total > 0 {
                mem.slots_total
            } else {
                mem.slots.len() as u32
            }
        ),
    )];
    if state.subpage == DevicePage::Details {
        for (si, slot) in mem.slots.iter().enumerate() {
            specs.push((
                slot.locator
                    .clone()
                    .unwrap_or_else(|| format!("Slot {}", si + 1)),
                format!(
                    "{} · {} MHz",
                    unit.memory(slot.capacity.unwrap_or(0) as f64),
                    slot.configured_speed.or(slot.speed).unwrap_or(0)
                ),
            ));
        }
    }

    StackPanel::new()
        .spacing(14.0)
        .children((header, chart, comp_bar, build_two_column_stats(kpis, specs, pal)))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_disk_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    idx: usize,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(disk) = snap.hardware.disks.get(idx) else {
        return TextBlock::new().text("—").into();
    };
    let disk_idx = disk.info.index;
    let header = build_device_header(
        format!("{} {disk_idx}", i18n::t("common.resource.disk")),
        disk.info.model.clone(),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );

    let active_chart = Border::new()
        .height(185.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock.clone(),
            i18n::t("performance.disk.activeTime"),
            "100%".into(),
            None,
            "60 s".into(),
            "0".into(),
            None,
            None,
            series_pts(timeline, &SeriesKey::DiskActive(disk_idx)),
            None,
            DEFAULT_SPAN_MS,
            100.0,
            pal.io,
            pal.io,
            false,
            "%",
            pal,
        ));

    let read_pts = series_pts(timeline, &SeriesKey::DiskRead(disk_idx));
    let write_pts = series_pts(timeline, &SeriesKey::DiskWrite(disk_idx));
    let max_rate = read_pts
        .iter()
        .chain(write_pts.iter())
        .filter_map(|(_, v)| *v)
        .fold(1024.0 * 1024.0, f64::max);
    let rate_chart = Border::new()
        .height(175.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock,
            i18n::t("performance.disk.transferRate"),
            unit.rate(max_rate),
            None,
            "60 s".into(),
            "0".into(),
            Some(i18n::t("performance.disk.read")),
            Some(i18n::t("performance.disk.write")),
            read_pts,
            Some(write_pts),
            DEFAULT_SPAN_MS,
            max_rate,
            pal.io,
            pal.io,
            true,
            " B/s",
            pal,
        ));

    let kpis = vec![
        (
            i18n::t("performance.disk.activeTime"),
            disk.active
                .map(|a| format!("{a:.0}%"))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.disk.readSpeed"),
            disk.read
                .map(|r| unit.rate(r as f64))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.disk.writeSpeed"),
            disk.write
                .map(|w| unit.rate(w as f64))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.disk.responseTime"),
            disk.response_ms
                .map(|ms| format!("{ms:.1} ms"))
                .unwrap_or_else(|| "—".into()),
        ),
    ];
    let specs = vec![
        (
            i18n::t("performance.disk.capacity"),
            unit.capacity(disk.info.size as f64),
        ),
        (
            i18n::t("common.resource.temperature"),
            disk.temperature
                .map(|t| format!("{t:.0} °C"))
                .unwrap_or_else(|| "—".into()),
        ),
    ];

    StackPanel::new()
        .spacing(12.0)
        .children((header, active_chart, rate_chart, build_two_column_stats(kpis, specs, pal)))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_network_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    idx: usize,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(nic) = snap.hardware.nics.get(idx) else {
        return TextBlock::new().text("—").into();
    };
    let header = build_device_header(
        format!("{} {idx}", i18n::t("common.resource.network")),
        nic.info.name.clone(),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );

    let rx_pts = series_pts(timeline, &SeriesKey::NicRx(nic.info.id.clone()));
    let tx_pts = series_pts(timeline, &SeriesKey::NicTx(nic.info.id.clone()));
    let max_v = rx_pts
        .iter()
        .chain(tx_pts.iter())
        .filter_map(|(_, v)| *v)
        .fold(1024.0 * 1024.0, f64::max);

    let chart = Border::new()
        .height(246.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock,
            i18n::t("performance.network.throughput"),
            unit.rate(max_v),
            None,
            "60 s".into(),
            "0".into(),
            Some(i18n::t("performance.network.receive")),
            Some(i18n::t("performance.network.send")),
            rx_pts,
            Some(tx_pts),
            DEFAULT_SPAN_MS,
            max_v,
            pal.net,
            pal.net,
            true,
            " B/s",
            pal,
        ));

    let kpis = vec![
        (
            i18n::t("performance.network.receive"),
            unit.rate(nic.rx as f64),
        ),
        (i18n::t("performance.network.send"), unit.rate(nic.tx as f64)),
    ];
    let specs = vec![
        (
            i18n::t("performance.network.linkSpeed"),
            argus_view_logic::units::link_speed(nic.info.link_speed as f64),
        ),
        (
            i18n::t("performance.network.ipv4"),
            nic.info.ipv4.first().cloned().unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.network.ipv6"),
            nic.info.ipv6.first().cloned().unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.network.mac"),
            nic.info.mac.clone().unwrap_or_else(|| "—".into()),
        ),
    ];

    StackPanel::new()
        .spacing(14.0)
        .children((header, chart, build_two_column_stats(kpis, specs, pal)))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_gpu_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    idx: usize,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(gpu) = snap.hardware.gpus.get(idx) else {
        return TextBlock::new().text("—").into();
    };
    let header = build_device_header(
        format!("{} {idx}", i18n::t("common.resource.gpu")),
        gpu.info.name.clone(),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );

    let chart = Border::new()
        .height(236.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock,
            i18n::t("performance.gpu.utilization"),
            "100%".into(),
            None,
            "60 s".into(),
            "0".into(),
            None,
            None,
            series_pts(timeline, &SeriesKey::GpuUtil(gpu.info.id.clone())),
            None,
            DEFAULT_SPAN_MS,
            100.0,
            pal.gpu,
            pal.gpu,
            false,
            "%",
            pal,
        ));

    let kpis = vec![
        (
            i18n::t("performance.gpu.utilization"),
            format!("{:.1}%", gpu.util),
        ),
        (
            i18n::t("performance.gpu.dedicatedMemory"),
            format!(
                "{} / {}",
                unit.memory(gpu.dedicated_used as f64),
                unit.memory(gpu.info.dedicated_total as f64)
            ),
        ),
        (
            i18n::t("performance.gpu.sharedMemory"),
            format!(
                "{} / {}",
                unit.memory(gpu.shared_used as f64),
                unit.memory(gpu.info.shared_total as f64)
            ),
        ),
    ];
    let mut specs = vec![
        (
            i18n::t("performance.gpu.temperature"),
            gpu.temperature
                .map(|t| format!("{t:.0} °C"))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.gpu.power"),
            gpu.board_power
                .map(|w| format!("{w:.1} W"))
                .unwrap_or_else(|| "—".into()),
        ),
        (
            i18n::t("performance.gpu.fan"),
            gpu.fan_rpm
                .map(|r| format!("{r} RPM"))
                .unwrap_or_else(|| "—".into()),
        ),
    ];
    if state.subpage == DevicePage::Details {
        for (ename, eval) in gpu.info.engines.iter().zip(gpu.engines.iter()) {
            specs.push((ename.clone(), format!("{eval:.1}%")));
        }
    }

    StackPanel::new()
        .spacing(14.0)
        .children((header, chart, build_two_column_stats(kpis, specs, pal)))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_npu_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    idx: usize,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(npu) = snap.hardware.npus.get(idx) else {
        return TextBlock::new().text("—").into();
    };
    let header = build_device_header(
        format!("{} {idx}", i18n::t("common.resource.npu")),
        npu.name.clone(),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );
    let chart = Border::new()
        .height(236.0)
        .content(perf_charts::timed_line_chart_canvas(
            invalidator,
            clock,
            i18n::t("performance.npu.utilizationChart"),
            "100%".into(),
            None,
            "60 s".into(),
            "0".into(),
            None,
            None,
            series_pts(timeline, &SeriesKey::NpuUtil(npu.id.clone())),
            None,
            DEFAULT_SPAN_MS,
            100.0,
            pal.npu,
            pal.npu,
            false,
            "%",
            pal,
        ));
    let kpis = vec![(
        i18n::t("performance.npu.utilization"),
        npu.util
            .map(|u| format!("{u:.1}%"))
            .unwrap_or_else(|| "—".into()),
    )];
    StackPanel::new()
        .spacing(14.0)
        .children((header, chart, build_two_column_stats(kpis, Vec::new(), pal)))
        .into()
}

fn build_battery_view<C: Component<Message = Message>>(
    state: &PerformanceState,
    snap: &Snapshot,
    idx: usize,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let Some(bat) = snap.hardware.batteries.get(idx) else {
        return TextBlock::new().text("—").into();
    };
    let header = build_device_header(
        i18n::t("performance.battery.title"),
        bat.info.name.clone(),
        state.subpage,
        Vec::new(),
        pal,
        cx,
    );
    let kpis = vec![
        (
            i18n::t("performance.battery.level"),
            format!("{:.0}%", bat.percent),
        ),
        (
            i18n::t("performance.battery.voltage"),
            bat.voltage
                .map(|v| format!("{v:.2} V"))
                .unwrap_or_else(|| "—".into()),
        ),
    ];
    let specs = vec![(
        i18n::t("performance.battery.cycles"),
        bat.info
            .cycle_count
            .map(|c| c.to_string())
            .unwrap_or_else(|| "—".into()),
    )];
    StackPanel::new()
        .spacing(14.0)
        .children((header, build_two_column_stats(kpis, specs, pal)))
        .into()
}
