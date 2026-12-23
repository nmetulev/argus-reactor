//! Upgraded History & Process Watch page matching `src-gpui`:
//! - Wired to real persisted `argus_core::history` (`series` + `table`) for 5m..30d/All ranges,
//!   seamlessly blending with live 60fps `Timeline` when recording starts.
//! - Top live-readings strip (`• CPU`, `• Memory`, `• Disk`, `+ Lane`), `Live` badge, and
//!   `System history | Process observation` segmented switch.
//! - Dual Y-axis (`100%` left / `°C` right), bottom timeline scrubber/navigator, and historical
//!   process table with `Moment | Range` switch, inline `Trend - CPU` sparklines, `Power usage`
//!   heat badges, search box, and `Columns` button.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_core::history::{HistorySeries, HistoryTable};
use argus_view_logic::model::{SeriesKey, Timeline};
use argus_view_logic::units::{ByteUnit, ByteUnitExt};
use windows_canvas::Invalidator;
use windows_reactor::*;

use crate::i18n;
use crate::message::{Message, ResizeTable};
use crate::perf_charts::{self, DEFAULT_SPAN_MS, GlideClock};
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistorySubView {
    #[default]
    System,
    Watch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryTableMode {
    #[default]
    Moment,
    Range,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryRange {
    #[default]
    M5,
    H1,
    H3,
    H6,
    D1,
    D3,
    D7,
    D30,
    All,
}

impl HistoryRange {
    pub const ALL: [Self; 9] = [
        Self::M5,
        Self::H1,
        Self::H3,
        Self::H6,
        Self::D1,
        Self::D3,
        Self::D7,
        Self::D30,
        Self::All,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::M5 => "5m",
            Self::H1 => "1h",
            Self::H3 => "3h",
            Self::H6 => "6h",
            Self::D1 => "1d",
            Self::D3 => "3d",
            Self::D7 => "7d",
            Self::D30 => "30d",
            Self::All => "all",
        }
    }

    pub const fn span_ms(self) -> i64 {
        match self {
            Self::M5 => 5 * 60 * 1000,
            Self::H1 => 60 * 60 * 1000,
            Self::H3 => 3 * 60 * 60 * 1000,
            Self::H6 => 6 * 60 * 60 * 1000,
            Self::D1 => 24 * 60 * 60 * 1000,
            Self::D3 => 3 * 24 * 60 * 60 * 1000,
            Self::D7 => 7 * 24 * 60 * 60 * 1000,
            Self::D30 => 30 * 24 * 60 * 60 * 1000,
            Self::All => 30 * 24 * 60 * 60 * 1000,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WatchRun {
    pub id: u64,
    pub pid: u32,
    pub name: String,
    pub active: bool,
    pub cpu_points: Vec<(f64, Option<f64>)>,
    pub mem_points: Vec<(f64, Option<f64>)>,
}

pub struct HistoryState {
    pub subview: HistorySubView,
    pub range: HistoryRange,
    pub table_mode: HistoryTableMode,
    pub table_search: String,
    pub table_col_widths: [f64; 6],
    pub zoom: f64,
    pub cursor_offset: usize,
    pub show_cpu_lane: bool,
    pub show_mem_lane: bool,
    pub show_disk_lane: bool,
    pub show_net_lane: bool,
    pub show_gpu_lane: bool,
    pub persisted_series: Option<HistorySeries>,
    pub persisted_table: Option<HistoryTable>,
    pub watch_runs: Vec<WatchRun>,
    pub selected_watch: Option<u64>,
    pub next_watch_id: u64,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            subview: HistorySubView::System,
            range: HistoryRange::M5,
            table_mode: HistoryTableMode::Moment,
            table_search: String::new(),
            table_col_widths: [260.0, 74.0, 86.0, 104.0, 114.0, 96.0],
            zoom: 1.0,
            cursor_offset: 0,
            show_cpu_lane: true,
            show_mem_lane: false,
            show_disk_lane: false,
            show_net_lane: false,
            show_gpu_lane: false,
            persisted_series: None,
            persisted_table: None,
            watch_runs: Vec::new(),
            selected_watch: None,
            next_watch_id: 1,
        }
    }
}

impl HistoryState {
    /// Queries real persisted `argus_core::history` data for the active range.
    pub fn load_persisted(&mut self, dir: &Path) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let (from, to) = if self.range == HistoryRange::All {
            argus_core::history::range(dir).unwrap_or((now_ms - self.range.span_ms(), now_ms))
        } else {
            (now_ms - self.range.span_ms(), now_ms)
        };
        let span = (to - from).max(60_000);
        let bucket = (span / 180).max(1000);
        let keys: Vec<String> = vec![
            "cpu".into(),
            "mem".into(),
            "disk".into(),
            "net".into(),
            "gpu".into(),
            "cpuTemp".into(),
        ];
        let s = argus_core::history::series(dir, from, to, bucket, from, &keys);
        if !s.ts.is_empty() {
            self.persisted_series = Some(s);
        } else {
            self.persisted_series = None;
        }
        let tbl = argus_core::history::table(dir, from, to, "cpu", 24);
        if !tbl.processes.is_empty() {
            self.persisted_table = Some(tbl);
        } else {
            self.persisted_table = None;
        }
    }

    pub fn start_watch(&mut self, pid: u32, name: String) {
        let id = self.next_watch_id;
        self.next_watch_id = self.next_watch_id.wrapping_add(1);
        self.watch_runs.push(WatchRun {
            id,
            pid,
            name,
            active: true,
            cpu_points: Vec::new(),
            mem_points: Vec::new(),
        });
        self.selected_watch = Some(id);
    }

    pub fn stop_watch(&mut self, id: u64) {
        if let Some(run) = self.watch_runs.iter_mut().find(|r| r.id == id) {
            run.active = false;
        }
    }

    pub fn delete_watch(&mut self, id: u64) {
        self.watch_runs.retain(|r| r.id != id);
        if self.selected_watch == Some(id) {
            self.selected_watch = self.watch_runs.last().map(|r| r.id);
        }
    }

    pub fn sample_watches(&mut self, snap: &Snapshot) {
        let ts = snap.timestamp as f64;
        for run in &mut self.watch_runs {
            if !run.active {
                continue;
            }
            if let Some(p) = snap.processes.iter().find(|p| p.pid == run.pid) {
                run.cpu_points.push((ts, Some(p.cpu as f64)));
                run.mem_points.push((ts, Some(p.private_ws as f64)));
                if run.cpu_points.len() > 300 {
                    run.cpu_points.remove(0);
                    run.mem_points.remove(0);
                }
            } else {
                run.active = false;
            }
        }
    }
}

fn persisted_or_live_pts(
    state: &HistoryState,
    timeline: &Timeline,
    persisted_key: &str,
    live_key: &SeriesKey,
) -> (Vec<(f64, Option<f64>)>, f64) {
    if let Some(ref hs) = state.persisted_series
        && let Some(col) = hs.series.get(persisted_key)
        && hs.ts.len() >= 2
    {
        let pts: Vec<(f64, Option<f64>)> = hs
            .ts
            .iter()
            .zip(col.mean.iter())
            .map(|(&ts, &v)| (ts as f64, v))
            .collect();
        let span = ((state.range.span_ms() as f64) / state.zoom.max(1.0)).max(15_000.0);
        return (pts, span);
    }
    let pts = timeline.points(live_key).unwrap_or_default();
    let span = (DEFAULT_SPAN_MS / state.zoom.max(1.0)).max(15_000.0);
    (pts, span)
}

#[allow(clippy::too_many_arguments)]
pub fn build_history_page<C: Component<Message = Message>>(
    state: &HistoryState,
    snapshot: Option<&Arc<Snapshot>>,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    // Segmented switch: System history | Process observation + Live indicator + Range presets
    let sub_switch = Border::new()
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
                    Button::new()
                        .automation_name(i18n::t("history.page.system"))
                        .style(if state.subview == HistorySubView::System {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
                        .content(i18n::t("history.page.system"))
                        .on_click(cx.message(Message::SetHistorySubView(HistorySubView::System))),
                    Button::new()
                        .automation_name(i18n::t("history.watch.title"))
                        .style(if state.subview == HistorySubView::Watch {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
                        .content(i18n::t("history.watch.title"))
                        .on_click(cx.message(Message::SetHistorySubView(HistorySubView::Watch))),
                )),
        );

    let live_badge = Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(10.0)
        .padding(Thickness::new(8.0, 2.0, 8.0, 2.0))
        .vertical_alignment(VerticalAlignment::Center)
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(5.0)
                .children((
                    Ellipse::new()
                        .width(6.0)
                        .height(6.0)
                        .fill(argb(pal.net))
                        .vertical_alignment(VerticalAlignment::Center),
                    TextBlock::new()
                        .text(i18n::t("history.live.on"))
                        .font_family(SANS)
                        .font_size(11.0)
                        .foreground(argb(pal.ink)),
                )),
        );

    let top_bar = Border::new()
        .grid_row(0)
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(14.0, 6.0, 14.0, 6.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .spacing(10.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((sub_switch, live_badge)),
                    Border::new().grid_column(1),
                    StackPanel::new()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children(build_range_buttons(state, cx)),
                )),
        );

    let body: View = match state.subview {
        HistorySubView::System => {
            build_system_history(state, snapshot, timeline, invalidator, clock, unit, pal, cx)
        }
        HistorySubView::Watch => build_watch_view(state, invalidator, clock, unit, pal, cx),
    };

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((top_bar, Border::new().grid_row(1).content(body)))
        .into()
}

fn build_range_buttons<C: Component<Message = Message>>(
    state: &HistoryState,
    cx: &mut ViewContext<C>,
) -> Vec<View> {
    let mut out: Vec<View> = HistoryRange::ALL
        .into_iter()
        .map(|r| {
            let lbl = i18n::t(&format!("history.range.{}", r.key()));
            Button::new()
                .automation_name(lbl.clone())
                .style(if state.range == r {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Subtle
                })
                .padding(Thickness::new(7.0, 3.0, 7.0, 3.0))
                .content(lbl)
                .on_click(cx.message(Message::SetHistoryRange(r)))
                .into()
        })
        .collect();
    out.push(
        Button::new()
            .automation_name(i18n::t("history.range.custom"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
            .content(i18n::t("history.range.custom"))
            .on_click(cx.message(Message::OpenHistoryRangeDialog))
            .into(),
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn build_system_history<C: Component<Message = Message>>(
    state: &HistoryState,
    snapshot: Option<&Arc<Snapshot>>,
    timeline: &Timeline,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    // Top live-readings chips strip (`• CPU 20%`, `• Memory 8.2 GB`, `• Disk ...`, `+ Lane`)
    let cpu_now = snapshot
        .map(|s| format!("{:.0}%", s.system.cpu))
        .unwrap_or_else(|| "—".into());
    let mem_now = snapshot
        .map(|s| unit.memory(s.system.mem_used as f64))
        .unwrap_or_else(|| "—".into());
    let disk_now = snapshot
        .map(|s| {
            let bps: u64 = s
                .hardware
                .disks
                .iter()
                .map(|d| d.read.unwrap_or(0) + d.write.unwrap_or(0))
                .sum();
            unit.rate(bps as f64)
        })
        .unwrap_or_else(|| "—".into());
    let net_now = snapshot
        .map(|s| {
            let bps: u64 = s.hardware.nics.iter().map(|n| n.rx + n.tx).sum();
            unit.rate(bps as f64)
        })
        .unwrap_or_else(|| "—".into());

    let readings_strip = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            reading_chip(
                &i18n::t("common.resource.cpu"),
                &cpu_now,
                pal.cpu,
                state.show_cpu_lane,
                pal,
                cx.message(Message::ToggleHistoryLane("cpu".into())),
            ),
            reading_chip(
                &i18n::t("common.resource.memory"),
                &mem_now,
                pal.mem,
                state.show_mem_lane,
                pal,
                cx.message(Message::ToggleHistoryLane("mem".into())),
            ),
            reading_chip(
                &i18n::t("common.resource.disk"),
                &disk_now,
                pal.io,
                state.show_disk_lane,
                pal,
                cx.message(Message::ToggleHistoryLane("disk".into())),
            ),
            reading_chip(
                &i18n::t("common.resource.network"),
                &net_now,
                pal.net,
                state.show_net_lane,
                pal,
                cx.message(Message::ToggleHistoryLane("net".into())),
            ),
            reading_chip(
                &i18n::t("common.resource.gpu"),
                &snapshot
                    .and_then(|s| s.hardware.gpus.first())
                    .map(|g| format!("{:.0}%", g.util))
                    .unwrap_or_else(|| "—".into()),
                pal.gpu,
                state.show_gpu_lane,
                pal,
                cx.message(Message::ToggleHistoryLane("gpu".into())),
            ),
            Button::new()
                .automation_name(i18n::t("history.clearCursor"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                .content(format!("{:.1}x", state.zoom))
                .on_click(cx.message(Message::HistoryResetView)),
        ));

    let mut lanes: Vec<View> = vec![readings_strip.into()];
    let range_lbl = i18n::t(&format!("history.range.{}", state.range.key()));

    if state.show_cpu_lane {
        let (pts, span) = persisted_or_live_pts(state, timeline, "cpu", &SeriesKey::SystemCpu);
        let (temp_pts, _) =
            persisted_or_live_pts(state, timeline, "cpuTemp", &SeriesKey::CpuTemperature);
        let has_temp = temp_pts.iter().any(|(_, v)| v.is_some());
        lanes.push(
            Border::new()
                .height(210.0)
                .content(perf_charts::timed_line_chart_canvas(
                    invalidator,
                    clock.clone(),
                    i18n::t("common.resource.cpu"),
                    "100%".into(),
                    has_temp.then(|| "100 °C".into()),
                    range_lbl.clone(),
                    i18n::t("history.now"),
                    Some(i18n::t("common.resource.cpu")),
                    has_temp.then(|| i18n::t("common.resource.temperature")),
                    pts,
                    has_temp.then_some(temp_pts),
                    span,
                    100.0,
                    pal.cpu,
                    pal.temp,
                    true,
                    "%",
                    pal,
                ))
                .into(),
        );
    }
    if state.show_mem_lane {
        let mem_total = snapshot
            .map(|s| s.system.mem_total as f64)
            .unwrap_or(1.0)
            .max(1.0);
        let (pts, span) = persisted_or_live_pts(state, timeline, "mem", &SeriesKey::SystemMemUsed);
        lanes.push(
            Border::new()
                .height(145.0)
                .content(perf_charts::timed_line_chart_canvas(
                    invalidator,
                    clock.clone(),
                    i18n::t("common.resource.memory"),
                    unit.memory(mem_total),
                    None,
                    range_lbl.clone(),
                    i18n::t("history.now"),
                    None,
                    None,
                    pts,
                    None,
                    span,
                    mem_total,
                    pal.mem,
                    pal.mem,
                    false,
                    " B",
                    pal,
                ))
                .into(),
        );
    }
    if state.show_disk_lane {
        let (pts, span) = persisted_or_live_pts(state, timeline, "disk", &SeriesKey::TotalsDisk);
        let max_v = pts
            .iter()
            .filter_map(|(_, v)| *v)
            .fold(1024.0 * 1024.0, f64::max);
        lanes.push(
            Border::new()
                .height(135.0)
                .content(perf_charts::timed_line_chart_canvas(
                    invalidator,
                    clock.clone(),
                    i18n::t("common.resource.disk"),
                    unit.rate(max_v),
                    None,
                    range_lbl.clone(),
                    i18n::t("history.now"),
                    None,
                    None,
                    pts,
                    None,
                    span,
                    max_v,
                    pal.io,
                    pal.io,
                    false,
                    " B/s",
                    pal,
                ))
                .into(),
        );
    }
    if state.show_net_lane {
        let (pts, span) = persisted_or_live_pts(state, timeline, "net", &SeriesKey::TotalsNetwork);
        let max_v = pts
            .iter()
            .filter_map(|(_, v)| *v)
            .fold(1024.0 * 1024.0, f64::max);
        lanes.push(
            Border::new()
                .height(135.0)
                .content(perf_charts::timed_line_chart_canvas(
                    invalidator,
                    clock.clone(),
                    i18n::t("common.resource.network"),
                    unit.rate(max_v),
                    None,
                    range_lbl.clone(),
                    i18n::t("history.now"),
                    None,
                    None,
                    pts,
                    None,
                    span,
                    max_v,
                    pal.net,
                    pal.net,
                    false,
                    " B/s",
                    pal,
                ))
                .into(),
        );
    }
    if state.show_gpu_lane {
        let (pts, span) = persisted_or_live_pts(state, timeline, "gpu", &SeriesKey::TotalsGpu);
        lanes.push(
            Border::new()
                .height(135.0)
                .content(perf_charts::timed_line_chart_canvas(
                    invalidator,
                    clock,
                    i18n::t("common.resource.gpu"),
                    "100%".into(),
                    None,
                    range_lbl,
                    i18n::t("history.now"),
                    None,
                    None,
                    pts,
                    None,
                    span,
                    100.0,
                    pal.gpu,
                    pal.gpu,
                    false,
                    "%",
                    pal,
                ))
                .into(),
        );
    }

    // Bottom interactive timeline scrubber / navigator bar
    let scrubber = Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(6.0)
        .padding(Thickness::new(10.0, 6.0, 10.0, 6.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .column_spacing(10.0)
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children((
                            Button::new()
                                .automation_name(i18n::t("history.earliest"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .content("⏮")
                                .on_click(cx.message(Message::HistoryJumpEdge(false))),
                            Button::new()
                                .automation_name(i18n::t("history.now"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .content("⏭")
                                .on_click(cx.message(Message::HistoryJumpEdge(true))),
                        )),
                    Slider::new()
                        .grid_column(1)
                        .automation_name(i18n::t("history.page.system"))
                        .minimum(1.0)
                        .maximum(16.0)
                        .value(state.zoom)
                        .vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children((
                            Button::new()
                                .automation_name("Zoom out")
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(7.0, 2.0, 7.0, 2.0))
                                .content("−")
                                .on_click(cx.message(Message::HistoryZoom(0.67))),
                            Button::new()
                                .automation_name("Zoom in")
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(7.0, 2.0, 7.0, 2.0))
                                .content("+")
                                .on_click(cx.message(Message::HistoryZoom(1.5))),
                        )),
                )),
        );
    lanes.push(scrubber.into());

    // Historical process table header: Moment | Range switch + Search box + Columns button
    let table_toolbar = Grid::new()
        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto, GridLength::Auto])
        .column_spacing(8.0)
        .children((
            Border::new()
                .grid_column(0)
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
                            Button::new()
                                .automation_name(i18n::t("history.table.modeMoment"))
                                .style(if state.table_mode == HistoryTableMode::Moment {
                                    ButtonStyle::Accent
                                } else {
                                    ButtonStyle::Subtle
                                })
                                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                                .content(i18n::t("history.table.modeMoment"))
                                .on_click(cx.message(Message::SetHistoryTableMode(
                                    HistoryTableMode::Moment,
                                ))),
                            Button::new()
                                .automation_name(i18n::t("history.table.modeRange"))
                                .style(if state.table_mode == HistoryTableMode::Range {
                                    ButtonStyle::Accent
                                } else {
                                    ButtonStyle::Subtle
                                })
                                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                                .content(i18n::t("history.table.modeRange"))
                                .on_click(cx.message(Message::SetHistoryTableMode(
                                    HistoryTableMode::Range,
                                ))),
                        )),
                ),
            Border::new().grid_column(1),
            TextBox::new()
                .grid_column(2)
                .automation_name(i18n::t("history.table.search"))
                .placeholder_text(i18n::t("history.table.search"))
                .width(220.0)
                .text(state.table_search.clone())
                .on_text_changed(cx.callback(|s: Rc<str>| {
                    Message::HistoryTableSearchChanged(s.to_string())
                })),
            Button::new()
                .grid_column(3)
                .automation_name(i18n::t("history.table.columns"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                .content(i18n::t("history.table.columns"))
                .on_click(cx.message(Message::OpenColumnChooser)),
        ));
    lanes.push(table_toolbar.into());

    // Historical process rows (persisted HistoryTable when in Range mode & available, else live snapshot)
    let q = state.table_search.trim().to_ascii_lowercase();
    let table_rows = build_history_table_rows(state, snapshot, timeline, &q, unit, pal, cx);
    lanes.push(
        Border::new()
            .background(argb(pal.layer))
            .border_brush(argb(pal.stroke))
            .border_thickness(1.0)
            .corner_radius(6.0)
            .content(StackPanel::new().children(table_rows))
            .into(),
    );

    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(16.0, 12.0, 16.0, 16.0))
                .content(StackPanel::new().spacing(12.0).children(lanes)),
        )
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_history_table_rows<C: Component<Message = Message>>(
    state: &HistoryState,
    snapshot: Option<&Arc<Snapshot>>,
    timeline: &Timeline,
    q: &str,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> Vec<View> {
    let hw = state.table_col_widths;
    let cols = [
        GridLength::Pixel(hw[0]),
        GridLength::Pixel(hw[1]),
        GridLength::Pixel(hw[2]),
        GridLength::Pixel(hw[3]),
        GridLength::Pixel(hw[4]),
        GridLength::Pixel(hw[5]),
        GridLength::STAR,
    ];

    let mk_head = |lbl: String, idx: usize, right: bool, min_w: f64, max_w: f64, cx: &mut ViewContext<C>| -> View {
        let mut tb = TextBlock::new()
            .grid_column(0)
            .text(lbl)
            .font_family(SANS)
            .font_size(11.5)
            .text_trimming(TextTrimming::CharacterEllipsis)
            .foreground(argb(pal.ink2))
            .vertical_alignment(VerticalAlignment::Center);
        if right {
            tb = tb.horizontal_alignment(HorizontalAlignment::Right);
        }
        let key = idx.to_string();
        let cur_w = hw[idx];
        let cb = cx.callback(move |_: PointerEventInfo| Message::BeginColResize {
            table: ResizeTable::History,
            key: key.clone(),
            start_width: cur_w,
            min_w,
            max_w,
        });
        let grip = Border::new()
            .grid_column(1)
            .width(10.0)
            .height(22.0)
            .background(argb(0x0100_0000))
            .vertical_alignment(VerticalAlignment::Center)
            .on_pointer_pressed(move |info| cb.call(info))
            .content(
                Border::new()
                    .width(1.0)
                    .height(12.0)
                    .background(argb(pal.stroke_strong))
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center),
            );
        Grid::new()
            .grid_column(idx as i32)
            .columns([GridLength::STAR, GridLength::Pixel(10.0)])
            .children((tb, grip))
            .into()
    };

    let header = Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(12.0, 6.0, 12.0, 6.0))
        .content(
            Grid::new().columns(cols).column_spacing(10.0).children((
                mk_head(i18n::t("processes.column.name.label"), 0, false, 120.0, 600.0, cx),
                mk_head(i18n::t("processes.column.pid.label"), 1, true, 56.0, 140.0, cx),
                mk_head(i18n::t("processes.column.cpu.label"), 2, true, 56.0, 160.0, cx),
                mk_head(i18n::t("processes.column.mem.label"), 3, true, 64.0, 180.0, cx),
                mk_head(i18n::t("history.table.trend"), 4, false, 80.0, 240.0, cx),
                mk_head(i18n::t("processes.column.power.label"), 5, true, 76.0, 180.0, cx),
            )),
        );

    let mut out: Vec<View> = vec![header.into()];

    let logical_cpus = snapshot.map(|s| s.system.logical_cpus).unwrap_or(1).max(1);

    if state.table_mode == HistoryTableMode::Range
        && let Some(ref tbl) = state.persisted_table
    {
        for p in tbl
            .processes
            .iter()
            .filter(|p| q.is_empty() || p.name.to_ascii_lowercase().contains(q))
            .take(30)
        {
            let trend_vals: Vec<f64> = p.trend.iter().map(|v| v.unwrap_or(0.0)).collect();
            let trend_max = trend_vals.iter().copied().fold(5.0_f64, f64::max);
            let power_est = argus_core::power::estimate(p.cpu as f32, logical_cpus, 0.0, 0);
            out.push(history_process_row(
                p.pid,
                p.name.clone(),
                p.cpu,
                p.mem,
                power_est,
                trend_vals,
                trend_max,
                cols,
                unit,
                pal,
                cx,
            ));
        }
        return out;
    }

    if let Some(snap) = snapshot {
        let mut top: Vec<_> = snap
            .processes
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name.to_ascii_lowercase().contains(q)
                    || p.pid.to_string().contains(q)
            })
            .collect();
        top.sort_by(|a, b| {
            b.cpu
                .total_cmp(&a.cpu)
                .then_with(|| b.private_ws.cmp(&a.private_ws))
        });
        for p in top.into_iter().take(25) {
            let cpu = p.cpu as f64;
            let inst_key = p
                .instance_key
                .as_deref()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}:{}", p.pid, p.create_time));
            let trend: Vec<f64> = timeline
                .points(&SeriesKey::ProcessCpu(inst_key))
                .map(|pts| pts.into_iter().map(|(_, v)| v.unwrap_or(0.0)).collect())
                .filter(|v: &Vec<f64>| v.len() >= 2)
                .unwrap_or_else(|| vec![cpu, cpu]);
            let trend_max = trend.iter().copied().fold(5.0_f64, f64::max);
            let power_est = p.power.map(f64::from).unwrap_or_else(|| {
                argus_core::power::estimate(
                    p.cpu,
                    logical_cpus,
                    p.gpu,
                    p.disk_read.unwrap_or(0) + p.disk_write.unwrap_or(0),
                )
            });
            out.push(history_process_row(
                p.pid,
                p.name.to_string(),
                cpu,
                p.private_ws,
                power_est,
                trend,
                trend_max,
                cols,
                unit,
                pal,
                cx,
            ));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn history_process_row<C: Component<Message = Message>>(
    pid: u32,
    name: String,
    cpu: f64,
    mem: u64,
    power_est: f64,
    trend: Vec<f64>,
    trend_max: f64,
    cols: [GridLength; 7],
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let menu_cb = cx.callback(|(pid, name, act): (u32, String, String)| {
        Message::HistoryRowMenuAction {
            pid,
            name,
            action: act,
        }
    });
    let pname_menu = name.clone();
    let menu = Menu::new(
        [
            MenuItem::item("watch", i18n::t("history.watch.start")),
            MenuItem::item("go-process", i18n::t("common.goToProcess")),
            MenuItem::item("copy-name", i18n::t("common.copyName")),
        ],
        move |k: Key| {
            menu_cb.call((pid, pname_menu.clone(), k.as_str().unwrap_or("").to_owned()));
        },
    );

    let level = argus_view_logic::columns::power_level(power_est);
    let power_label = argus_view_logic::columns::power_label(power_est);
    let power_bg = match level {
        4 => (pal.danger & 0x00FF_FFFF) | 0x3300_0000,
        3 => (pal.io & 0x00FF_FFFF) | 0x3800_0000,
        2 => (pal.io & 0x00FF_FFFF) | 0x2200_0000,
        _ => pal.layer_strong,
    };

    Border::new()
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(12.0, 5.0, 12.0, 5.0))
        .content(
            Grid::new().columns(cols).column_spacing(10.0).children((
                TextBlock::new()
                    .grid_column(0)
                    .text(name)
                    .font_family(SANS)
                    .font_size(12.0)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .foreground(argb(pal.ink))
                    .vertical_alignment(VerticalAlignment::Center),
                TextBlock::new()
                    .grid_column(1)
                    .text(pid.to_string())
                    .font_family(MONO)
                    .font_size(11.5)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .foreground(argb(pal.ink2)),
                TextBlock::new()
                    .grid_column(2)
                    .text(format!("{cpu:.1}%"))
                    .font_family(MONO)
                    .font_size(11.5)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .foreground(argb(pal.cpu)),
                TextBlock::new()
                    .grid_column(3)
                    .text(unit.memory(mem as f64))
                    .font_family(MONO)
                    .font_size(11.5)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .foreground(argb(pal.mem)),
                Border::new()
                    .grid_column(4)
                    .height(20.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(perf_charts::inline_sparkline(trend, trend_max, pal.cpu, pal)),
                Border::new()
                    .grid_column(5)
                    .background(argb(power_bg))
                    .corner_radius(4.0)
                    .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(
                        TextBlock::new()
                            .text(power_label)
                            .font_family(SANS)
                            .font_size(10.5)
                            .foreground(argb(pal.ink)),
                    ),
            )),
        )
        .menu(menu)
}

fn build_watch_view<C: Component<Message = Message>>(
    state: &HistoryState,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    unit: ByteUnit,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    if state.watch_runs.is_empty() {
        return Border::new()
            .padding(Thickness::new(24.0, 24.0, 24.0, 24.0))
            .content(
                StackPanel::new()
                    .spacing(10.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(i18n::t("history.watch.empty"))
                            .font_family(SANS)
                            .font_size(13.0)
                            .foreground(argb(pal.ink2)),
                        Button::new()
                            .automation_name(i18n::t("history.watch.openProcesses"))
                            .style(ButtonStyle::Accent)
                            .content(i18n::t("history.watch.openProcesses"))
                            .on_click(cx.message(Message::SelectPage(
                                argus_view_logic::page::Page::Processes,
                            ))),
                    )),
            )
            .into();
    }

    let run_items: Vec<View> = state
        .watch_runs
        .iter()
        .map(|run| {
            let rid = run.id;
            let active = state.selected_watch == Some(rid);
            Button::new()
                .automation_name(format!("{} (PID {})", run.name, run.pid))
                .style(if active {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Subtle
                })
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .content(format!(
                    "{} (PID {}){}",
                    run.name,
                    run.pid,
                    if run.active { " ●" } else { "" }
                ))
                .on_click(cx.message(Message::SelectWatchRun(rid)))
                .into()
        })
        .collect();

    let detail: View = if let Some(run) = state
        .selected_watch
        .and_then(|id| state.watch_runs.iter().find(|r| r.id == id))
        .or_else(|| state.watch_runs.last())
    {
        let rid = run.id;
        let mem_max = run
            .mem_points
            .iter()
            .filter_map(|(_, v)| *v)
            .fold(1024.0 * 1024.0, f64::max);
        StackPanel::new()
            .spacing(12.0)
            .children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        TextBlock::new()
                            .text(format!("{} (PID {})", run.name, run.pid))
                            .font_family(SANS)
                            .font_size(16.0)
                            .foreground(argb(pal.ink)),
                        Button::new()
                            .automation_name(i18n::t("history.watch.stop"))
                            .style(ButtonStyle::Subtle)
                            .is_enabled(run.active)
                            .content(i18n::t("history.watch.stop"))
                            .on_click(cx.message(Message::StopWatchRun(rid))),
                        Button::new()
                            .automation_name(i18n::t("history.watch.delete"))
                            .style(ButtonStyle::Subtle)
                            .content(i18n::t("history.watch.delete"))
                            .on_click(cx.message(Message::DeleteWatchRun(rid))),
                    )),
                Border::new()
                    .height(175.0)
                    .content(perf_charts::timed_line_chart_canvas(
                        invalidator,
                        clock.clone(),
                        i18n::t("common.resource.cpu"),
                        "100%".into(),
                        None,
                        "60 s".into(),
                        "0".into(),
                        None,
                        None,
                        run.cpu_points.clone(),
                        None,
                        DEFAULT_SPAN_MS,
                        100.0,
                        pal.cpu,
                        pal.cpu,
                        false,
                        "%",
                        pal,
                    )),
                Border::new()
                    .height(175.0)
                    .content(perf_charts::timed_line_chart_canvas(
                        invalidator,
                        clock,
                        i18n::t("common.resource.memory"),
                        unit.memory(mem_max),
                        None,
                        "60 s".into(),
                        "0".into(),
                        None,
                        None,
                        run.mem_points.clone(),
                        None,
                        DEFAULT_SPAN_MS,
                        mem_max,
                        pal.mem,
                        pal.mem,
                        false,
                        " B",
                        pal,
                    )),
            ))
            .into()
    } else {
        Border::new().into()
    };

    Grid::new()
        .columns([GridLength::Pixel(220.0), GridLength::STAR])
        .children((
            Border::new()
                .grid_column(0)
                .background(argb(pal.layer))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 1.0, 0.0))
                .padding(Thickness::new(8.0, 8.0, 8.0, 8.0))
                .content(StackPanel::new().spacing(4.0).children(run_items)),
            Border::new()
                .grid_column(1)
                .padding(Thickness::new(16.0, 14.0, 16.0, 14.0))
                .content(detail),
        ))
        .into()
}

fn reading_chip(
    label: &str,
    value: &str,
    dot_color: u32,
    active: bool,
    pal: Palette,
    on_click: Callback<()>,
) -> View {
    Border::new()
        .background(argb(if active { pal.control_checked } else { pal.layer }))
        .border_brush(argb(if active { pal.stroke_strong } else { pal.stroke }))
        .border_thickness(1.0)
        .corner_radius(6.0)
        .content(
            Button::new()
                .automation_name(format!("{label} {value}"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            Ellipse::new()
                                .width(7.0)
                                .height(7.0)
                                .fill(argb(dot_color))
                                .vertical_alignment(VerticalAlignment::Center),
                            TextBlock::new()
                                .text(format!("{label}  {value}"))
                                .font_family(MONO)
                                .font_size(11.5)
                                .foreground(argb(if active { pal.ink } else { pal.ink2 })),
                        )),
                )
                .on_click(on_click),
        )
        .into()
}
