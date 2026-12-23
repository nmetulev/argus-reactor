//! Hardware-accelerated 60fps Direct2D/DirectWrite Performance & History charts via `windows-canvas`:
//! - Continuous 60fps `GlideClock` advancing `display_now_ms` smoothly behind `latest_sample_ts_ms`
//! - True timestamp-projected X-axis `[display_now - span_ms, display_now]` so curves glide smoothly from the right edge
//! - Monotone cubic Hermite Bezier curves with vertical gradient area fill
//! - Dashed secondary series (Kernel time) in the same primary accent color with subtle deeper fill
//! - Right-aligned ceiling (`100%`), bottom time axis (`60 seconds` / `0`), series legend,
//!   resource-tinted 1px border, and interactive pointer hover crosshair + riding dot + readout tooltip.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use windows_canvas::Invalidator;
use windows_reactor::{
    Border, Grid, GridLength, HorizontalAlignment, Orientation, StackPanel, TextBlock,
    TextTrimming, Thickness, VerticalAlignment, View,
};

use crate::theme::{Palette, argb};
use crate::tiled_charts;

pub const DEFAULT_SPAN_MS: f64 = 60_000.0;

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

/// Shared glide clock tracking the latest 1 Hz snapshot timestamp and sequence number so all
/// tiled curves glide smoothly right-to-left via Composition `Translation.X`.
#[derive(Clone, Debug)]
pub struct GlideClock {
    pub latest_ts_ms: f64,
    pub last_sample_instant: Instant,
    pub interval_ms: f64,
    pub seq: u64,
    pub paused: bool,
    pub animate: bool,
}

impl Default for GlideClock {
    fn default() -> Self {
        Self {
            latest_ts_ms: 0.0,
            last_sample_instant: Instant::now(),
            interval_ms: 1000.0,
            seq: 0,
            paused: false,
            animate: true,
        }
    }
}

impl GlideClock {
    pub fn on_sample(&mut self, ts_ms: f64, interval_ms: f64) {
        self.latest_ts_ms = ts_ms;
        self.last_sample_instant = Instant::now();
        self.interval_ms = interval_ms.max(250.0);
        self.seq = self.seq.wrapping_add(1);
    }
}

/// Zero-SwapChainPanel Performance / History hero chart:
/// - Top-left title & right-aligned ceiling (`100%`, optional secondary `°C`)
/// - Resource-tinted 1px bordered plot area with static WinUI gridlines + 1 Hz HiDPI
///   `<=512x512` tiled Bezier curve gliding smoothly via DirectComposition `Translation.X`
/// - Bottom time axis (`60 s` left, `0` right) + optional series legend (`— Total  -- Kernel time`).
#[allow(clippy::too_many_arguments)]
pub fn timed_line_chart_canvas(
    _invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    title: String,
    top_right_label: String,
    secondary_right_label: Option<String>,
    bottom_left_label: String,
    bottom_right_label: String,
    primary_legend: Option<String>,
    secondary_legend: Option<String>,
    primary: Vec<(f64, Option<f64>)>,
    secondary: Option<Vec<(f64, Option<f64>)>>,
    span_ms: f64,
    max_val: f64,
    primary_color: u32,
    secondary_color: u32,
    secondary_dashed: bool,
    _value_suffix: &'static str,
    pal: Palette,
) -> View {
    let seq = clock.borrow().seq;
    let right_hdr = if let Some(sec_lbl) = secondary_right_label {
        format!("{top_right_label}  ·  {sec_lbl}")
    } else {
        top_right_label
    };
    let header = Grid::new()
        .grid_row(0)
        .columns([GridLength::STAR, GridLength::Auto])
        .margin(Thickness::new(0.0, 0.0, 0.0, 3.0))
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(title.clone())
                .font_family(SANS)
                .font_size(11.5)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .foreground(argb(pal.ink2)),
            TextBlock::new()
                .grid_column(1)
                .text(right_hdr)
                .font_family(MONO)
                .font_size(11.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .foreground(argb(pal.ink3)),
        ));

    let border_col = (primary_color & 0x00FF_FFFF) | 0x6100_0000;
    let key = format!("hero-curve-{title}-{primary_color:08x}");
    let curve = tiled_charts::gliding_tiled_curve(
        &key,
        &primary,
        secondary.as_deref(),
        clock,
        span_ms,
        max_val,
        primary_color,
        secondary_color,
        secondary_dashed,
        984.0,
        196.0,
        1.7,
        false,
        seq,
    );

    let plot_box = Border::new()
        .grid_row(1)
        .background(argb(pal.layer))
        .border_brush(argb(border_col))
        .border_thickness(1.0)
        .corner_radius(5.0)
        .content(Grid::new().children((
            tiled_charts::gridlines_overlay(pal.stroke),
            curve,
        )));

    let axis_row = Grid::new()
        .grid_row(2)
        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .margin(Thickness::new(0.0, 3.0, 0.0, 0.0))
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(bottom_left_label)
                .font_family(MONO)
                .font_size(10.5)
                .foreground(argb(pal.ink3)),
            Border::new().grid_column(1),
            TextBlock::new()
                .grid_column(2)
                .text(bottom_right_label)
                .font_family(MONO)
                .font_size(10.5)
                .horizontal_alignment(HorizontalAlignment::Right)
                .foreground(argb(pal.ink3)),
        ));

    let mut rows = vec![GridLength::Auto, GridLength::STAR, GridLength::Auto];
    let mut children: Vec<View> = vec![header.into(), plot_box.into(), axis_row.into()];

    if let Some(p_leg) = primary_legend {
        rows.push(GridLength::Auto);
        let mut leg_items: Vec<View> = vec![
            Border::new()
                .width(12.0)
                .height(2.0)
                .background(argb(primary_color))
                .vertical_alignment(VerticalAlignment::Center)
                .into(),
            TextBlock::new()
                .text(p_leg)
                .font_family(SANS)
                .font_size(11.0)
                .foreground(argb(pal.ink2))
                .vertical_alignment(VerticalAlignment::Center)
                .into(),
        ];
        if let Some(s_leg) = secondary_legend {
            leg_items.push(Border::new().width(10.0).into());
            leg_items.push(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(2.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        Border::new()
                            .width(5.0)
                            .height(2.0)
                            .background(argb(secondary_color)),
                        Border::new()
                            .width(5.0)
                            .height(2.0)
                            .background(argb(secondary_color)),
                    ))
                    .into(),
            );
            leg_items.push(
                TextBlock::new()
                    .text(s_leg)
                    .font_family(SANS)
                    .font_size(11.0)
                    .foreground(argb(pal.ink2))
                    .vertical_alignment(VerticalAlignment::Center)
                    .into(),
            );
        }
        children.push(
            StackPanel::new()
                .grid_row(3)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .margin(Thickness::new(0.0, 2.0, 0.0, 0.0))
                .children(leg_items)
                .into(),
        );
    }

    Grid::new().rows(rows).children(children).into()
}

/// Multi-core logical processor grid (0 SwapChainPanels — 1 Hz tiled bitmaps + Composition glide).
#[derive(Clone)]
pub struct CoreTile {
    pub label: String,
    pub series: Vec<(f64, Option<f64>)>,
    pub color: u32,
}

pub fn logical_cores_canvas(
    _invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    tiles: Vec<CoreTile>,
    pal: Palette,
) -> View {
    let n = tiles.len();
    if n == 0 {
        return Border::new().into();
    }
    let cols = if n <= 4 {
        2
    } else if n <= 16 {
        4
    } else if n <= 36 {
        6
    } else {
        8
    };
    let rows = n.div_ceil(cols);
    let seq = clock.borrow().seq;
    let cell_views: Vec<View> = tiles
        .into_iter()
        .enumerate()
        .map(|(i, tile)| {
            let c = (i % cols) as i32;
            let r = (i / cols) as i32;
            let border_col = (tile.color & 0x00FF_FFFF) | 0x4D00_0000;
            let key = format!("core-curve-{i}");
            let curve = tiled_charts::gliding_tiled_curve(
                &key,
                &tile.series,
                None,
                clock.clone(),
                DEFAULT_SPAN_MS,
                100.0,
                tile.color,
                tile.color,
                false,
                160.0,
                44.0,
                1.3,
                false,
                seq,
            );
            Border::new()
                .grid_row(r)
                .grid_column(c)
                .background(argb(pal.layer_strong))
                .border_brush(argb(border_col))
                .border_thickness(1.0)
                .corner_radius(5.0)
                .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                .content(
                    Grid::new()
                        .rows([GridLength::Auto, GridLength::STAR])
                        .children((
                            TextBlock::new()
                                .grid_row(0)
                                .text(tile.label)
                                .font_family(MONO)
                                .font_size(10.5)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(pal.ink2)),
                            Border::new().grid_row(1).content(curve),
                        )),
                )
                .into()
        })
        .collect();

    Grid::new()
        .rows(vec![GridLength::STAR; rows])
        .columns(vec![GridLength::STAR; cols])
        .row_spacing(6.0)
        .column_spacing(6.0)
        .children(cell_views)
        .into()
}

/// Pure WinUI memory composition stacked bar (In use / Modified / Standby / Free) — 0 SwapChainPanels.
pub fn memory_composition_bar(
    in_use: u64,
    modified: u64,
    standby: u64,
    free: u64,
    pal: Palette,
) -> View {
    let total = (in_use + modified + standby + free).max(1) as f64;
    let w_use = (in_use as f64 / total * 1000.0).max(0.1);
    let w_mod = (modified as f64 / total * 1000.0).max(0.1);
    let w_std = (standby as f64 / total * 1000.0).max(0.1);
    let w_free = (free as f64 / total * 1000.0).max(0.1);
    let tint = |c: u32| (c & 0x00FF_FFFF) | 0xCC00_0000;

    Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb((pal.mem & 0x00FF_FFFF) | 0x5900_0000))
        .border_thickness(1.0)
        .corner_radius(5.0)
        .padding(1.0)
        .content(
            Grid::new()
                .columns([
                    GridLength::Star(w_use),
                    GridLength::Star(w_mod),
                    GridLength::Star(w_std),
                    GridLength::Star(w_free),
                ])
                .children((
                    Border::new().grid_column(0).background(argb(tint(pal.mem))),
                    Border::new().grid_column(1).background(argb(tint(pal.io))),
                    Border::new().grid_column(2).background(argb(tint(pal.cpu))),
                    Border::new().grid_column(3),
                )),
        )
        .into()
}

#[derive(Clone)]
pub struct RailSparklineItem {
    pub points: Vec<(f64, Option<f64>)>,
    pub max_val: f64,
    pub color: u32,
    pub selected: bool,
}

/// Zero-SwapChainPanel Performance device rail sparklines column (1 Hz tiny tiled bitmaps +
/// synced Composition `Translation.X` glide).
pub fn rail_sparklines_canvas(
    _invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    items: Vec<RailSparklineItem>,
    row_stride: f32,
    spark_h: f32,
    pal: Palette,
) -> View {
    let seq = clock.borrow().seq;
    let pad_y = ((row_stride - spark_h) * 0.5).max(1.0) as f64;
    let views: Vec<View> = items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let border_alpha: u32 = if item.selected { 0x99 } else { 0x59 };
            let border_col = (item.color & 0x00FF_FFFF) | (border_alpha << 24);
            let key = format!("rail-spark-{idx}");
            let curve = tiled_charts::gliding_tiled_curve(
                &key,
                &item.points,
                None,
                clock.clone(),
                DEFAULT_SPAN_MS,
                item.max_val,
                item.color,
                item.color,
                false,
                54.0,
                spark_h - 2.0,
                1.3,
                false,
                seq,
            );
            Border::new()
                .height(row_stride as f64)
                .padding(Thickness::new(0.0, pad_y, 0.0, pad_y))
                .content(
                    Border::new()
                        .height(spark_h as f64)
                        .background(argb(pal.layer_strong))
                        .border_brush(argb(border_col))
                        .border_thickness(1.0)
                        .corner_radius(4.0)
                        .content(curve),
                )
                .into()
        })
        .collect();

    StackPanel::new()
        .orientation(Orientation::Vertical)
        .spacing(0.0)
        .children(views)
        .into()
}

/// Pure WinUI inline mini sparkline for History process table (`Trend - CPU`) — 0 SwapChainPanels.
pub fn inline_sparkline(points: Vec<f64>, max_val: f64, color: u32, _pal: Palette) -> View {
    const BARS: usize = 12;
    let denom = max_val.max(1.0);
    let mut sampled = [0.0_f64; BARS];
    if !points.is_empty() {
        for (i, slot) in sampled.iter_mut().enumerate() {
            let idx = (i * points.len()) / BARS;
            *slot = points[idx.min(points.len() - 1)];
        }
    }
    let bar_fill = argb((color & 0x00FF_FFFF) | 0xD000_0000);
    let bars: Vec<View> = sampled
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let frac = (v / denom).clamp(0.0, 1.0);
            let h = (frac * 16.0).max(if v > 0.05 { 2.0 } else { 1.0 });
            Border::new()
                .grid_column(i as i32)
                .width(5.0)
                .height(h)
                .corner_radius(1.0)
                .background(bar_fill)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Bottom)
                .into()
        })
        .collect();

    Grid::new()
        .height(18.0)
        .columns([GridLength::STAR; BARS])
        .column_spacing(1.5)
        .children(bars)
        .into()
}
