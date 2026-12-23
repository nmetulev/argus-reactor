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

use windows_canvas::*;
use windows_reactor::{
    Border, Grid, GridLength, HorizontalAlignment, PointerEventInfo, RoutedCallback,
    VerticalAlignment, View,
};
use windows_text::{FontWeight, TextAlignment, TextFormat, WordWrapping};

use crate::theme::{Palette, argb, argb_to_colorf};

pub const DEFAULT_SPAN_MS: f64 = 60_000.0;

pub fn colorf_alpha(argb: u32, alpha: f32) -> ColorF {
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    ColorF::new(r, g, b, alpha)
}

/// Shared 60fps glide clock trailing `latest_sample_ts_ms` by one sample interval so curves
/// scroll continuously right-to-left between 1 Hz snapshots (matching `src-gpui/src/frontend/motion.rs`).
#[derive(Clone, Debug)]
pub struct GlideClock {
    pub latest_ts_ms: f64,
    pub last_sample_instant: Instant,
    pub interval_ms: f64,
    pub paused: bool,
    pub animate: bool,
}

impl Default for GlideClock {
    fn default() -> Self {
        Self {
            latest_ts_ms: 0.0,
            last_sample_instant: Instant::now(),
            interval_ms: 1000.0,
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
    }

    pub fn display_now_ms(&self) -> f64 {
        if self.latest_ts_ms <= 0.0 {
            return 0.0;
        }
        if self.paused || !self.animate {
            return self.latest_ts_ms;
        }
        let elapsed_ms = self.last_sample_instant.elapsed().as_secs_f64() * 1000.0;
        self.latest_ts_ms - self.interval_ms + elapsed_ms.min(self.interval_ms)
    }
}

/// Computes Fritsch-Carlson monotone cubic Hermite tangents for smooth, non-overshooting curves.
pub fn compute_monotone_tangents(pts: &[Vector2]) -> Vec<f32> {
    let n = pts.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let mut d = vec![0.0f32; n - 1];
    for i in 0..n - 1 {
        let dx = (pts[i + 1].x - pts[i].x).max(1e-4);
        d[i] = (pts[i + 1].y - pts[i].y) / dx;
    }
    let mut m = vec![0.0f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        if d[i - 1] * d[i] <= 0.0 {
            m[i] = 0.0;
        } else {
            m[i] = 0.5 * (d[i - 1] + d[i]);
        }
    }
    for i in 0..n - 1 {
        if d[i].abs() < 1e-6 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / d[i];
            let b = m[i + 1] / d[i];
            let h = (a * a + b * b).sqrt();
            if h > 3.0 {
                let t = 3.0 / h;
                m[i] = t * a * d[i];
                m[i + 1] = t * b * d[i];
            }
        }
    }
    m
}

/// Projects `(timestamp_ms, Option<f64>)` samples onto `[window_end_ms - span_ms, window_end_ms]`
/// and draws smooth monotone cubic Bezier curves with vertical gradient fills.
#[allow(clippy::too_many_arguments)]
pub fn draw_timed_series(
    ctx: &DrawContext<'_>,
    rect: Rect,
    primary: &[(f64, Option<f64>)],
    secondary: Option<&[(f64, Option<f64>)]>,
    window_end_ms: f64,
    span_ms: f64,
    max_val: f64,
    primary_color: u32,
    secondary_color: u32,
    secondary_dashed: bool,
    grid_color: u32,
    show_grid: bool,
    stroke_width: f32,
) -> Result<()> {
    let left = rect.left;
    let top = rect.top;
    let width = rect.width().max(1.0);
    let height = rect.height().max(1.0);
    let bottom = top + height;

    if show_grid {
        let grid_brush = ctx.create_solid_brush(colorf_alpha(grid_color, 0.24))?;
        for r in 1..4 {
            let y = top + height * (r as f32 / 4.0);
            ctx.draw_line(
                Vector2::new(left, y),
                Vector2::new(left + width, y),
                &grid_brush,
                1.0,
            );
        }
        for c in 1..6 {
            let x = left + width * (c as f32 / 6.0);
            ctx.draw_line(
                Vector2::new(x, top),
                Vector2::new(x, bottom),
                &grid_brush,
                1.0,
            );
        }
    }

    let span = span_ms.max(1000.0);
    let win_end = if window_end_ms > 0.0 {
        window_end_ms
    } else {
        primary.last().map(|(t, _)| *t).unwrap_or(0.0)
    };
    let win_start = win_end - span;
    let max_v = max_val.max(1e-3);
    let device = ctx.device();

    let project_runs = |series: &[(f64, Option<f64>)]| -> Vec<Vec<Vector2>> {
        let mut runs: Vec<Vec<Vector2>> = Vec::new();
        let mut current: Vec<Vector2> = Vec::new();
        for &(ts, val_opt) in series {
            if let Some(val) = val_opt {
                if ts < win_start - span * 0.25 || ts > win_end + span * 0.25 {
                    continue;
                }
                let t_norm = ((ts - win_start) / span) as f32;
                let x = left + t_norm * width;
                let y_norm = (val / max_v).clamp(0.0, 1.0) as f32;
                let y = bottom - 1.5 - y_norm * (height - 3.0);
                current.push(Vector2::new(x, y));
            } else if !current.is_empty() {
                runs.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            runs.push(current);
        }
        runs
    };

    ctx.with_clip(&rect, || {
        let draw_run = |pts: &[Vector2],
                        color: u32,
                        top_alpha: f32,
                        bot_alpha: f32,
                        width_px: f32,
                        dashed: bool|
         -> Result<()> {
            if pts.len() < 2 {
                return Ok(());
            }
            let tangents = compute_monotone_tangents(pts);
            let mut fill_b = PathBuilder::new(device)?;
            let mut line_b = PathBuilder::new(device)?;
            let first = pts[0];
            let mut area = fill_b.begin(Vector2::new(first.x, bottom)).line_to(first);
            let mut stroke = line_b.begin_hollow(first);
            for i in 0..pts.len() - 1 {
                let p0 = pts[i];
                let p1 = pts[i + 1];
                let h = (p1.x - p0.x) / 3.0;
                let c1 = Vector2::new(p0.x + h, (p0.y + h * tangents[i]).clamp(top, bottom));
                let c2 = Vector2::new(p1.x - h, (p1.y - h * tangents[i + 1]).clamp(top, bottom));
                area = area.bezier_to(c1, c2, p1);
                stroke = stroke.bezier_to(c1, c2, p1);
            }
            let last = pts[pts.len() - 1];
            fill_b = area.line_to(Vector2::new(last.x, bottom)).close();
            line_b = stroke.end_open();

            let stops = [
                GradientStop::new(0.0, colorf_alpha(color, top_alpha)),
                GradientStop::new(1.0, colorf_alpha(color, bot_alpha)),
            ];
            let grad = ctx.create_linear_gradient(
                Vector2::new(left, top),
                Vector2::new(left, bottom),
                &stops,
            )?;
            ctx.fill_path(&fill_b.build()?, &grad);

            let line_brush = ctx.create_solid_brush(colorf_alpha(color, if dashed { 0.85 } else { 1.0 }))?;
            let stroke_path = line_b.build()?;
            if dashed {
                let style = device
                    .create_stroke_style(&StrokeStyleBuilder::new().dash_style(DashStyle::Dash))?;
                ctx.draw_path_styled(&stroke_path, &line_brush, width_px, &style);
            } else {
                ctx.draw_path(&stroke_path, &line_brush, width_px);
            }
            Ok(())
        };

        for run in project_runs(primary) {
            let _ = draw_run(&run, primary_color, 0.28, 0.02, stroke_width, false);
        }

        if let Some(sec) = secondary {
            for run in project_runs(sec) {
                let _ = draw_run(
                    &run,
                    secondary_color,
                    if secondary_dashed { 0.16 } else { 0.18 },
                    0.02,
                    (stroke_width - 0.25).max(1.1),
                    secondary_dashed,
                );
            }
        }
    });
    Ok(())
}

/// Interactive 60fps time-series hero chart with:
/// - Top-left title & right-aligned ceiling (`100%`)
/// - Accent-tinted 1px plot border
/// - Bottom axis (`60 seconds` left, `0` right) + optional series legend (`— Total   -- Kernel time`)
/// - Pointer hover vertical hairline + riding dot + Fluent readout tooltip
#[allow(clippy::too_many_arguments)]
pub fn timed_line_chart_canvas(
    invalidator: &Invalidator,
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
    value_suffix: &'static str,
    pal: Palette,
) -> View {
    let primary = Rc::new(primary);
    let secondary = Rc::new(secondary);
    let hover_x: Rc<RefCell<Option<f32>>> = Rc::new(RefCell::new(None));
    let hover_x_draw = hover_x.clone();

    let label_fmt = Rc::new(
        TextFormat::new("Segoe UI Variable Text", 11.5).with_word_wrapping(WordWrapping::NoWrap),
    );
    let right_mono_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 11.0)
            .with_alignment(TextAlignment::Trailing)
            .with_word_wrapping(WordWrapping::NoWrap),
    );
    let left_mono_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 10.5).with_word_wrapping(WordWrapping::NoWrap),
    );
    let tip_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 11.0)
            .with_weight(FontWeight::SEMI_BOLD)
            .with_word_wrapping(WordWrapping::NoWrap),
    );

    let inv_move = invalidator.clone();
    let inv_exit = invalidator.clone();
    let hover_move = hover_x.clone();
    let hover_exit = hover_x;

    let canvas_view = canvas_invalidated(invalidator, move |ctx: &DrawContext<'_>| {
        ctx.clear(argb_to_colorf(pal.window_bg));
        let w = ctx.width;
        let h = ctx.height;
        if w < 60.0 || h < 56.0 {
            return Ok(());
        }

        let header_h = 20.0_f32;
        let has_legend = primary_legend.is_some();
        let footer_h = if has_legend { 34.0_f32 } else { 18.0_f32 };
        let plot_top = header_h + 2.0;
        let plot_h = (h - plot_top - footer_h).max(24.0);
        let plot_rect = Rect::from_xywh(1.0, plot_top, (w - 2.0).max(20.0), plot_h);

        let ink_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink))?;
        let ink2_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink2))?;
        let ink3_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink3))?;
        let primary_brush = ctx.create_solid_brush(argb_to_colorf(primary_color))?;
        let secondary_brush = ctx.create_solid_brush(argb_to_colorf(secondary_color))?;

        // Top header: title on left, right-aligned scale ceiling on right
        ctx.draw_text(
            &title,
            &label_fmt,
            &Rect::from_xywh(2.0, 1.0, (w * 0.65).max(40.0), header_h),
            &ink2_brush,
        );
        ctx.draw_text(
            &top_right_label,
            &right_mono_fmt,
            &Rect::from_xywh(w * 0.5, 1.0, (w * 0.5 - 2.0).max(40.0), header_h),
            &ink3_brush,
        );

        // Plot frame with subtle resource-accent 1px border tint
        let rr = RoundedRect::new(plot_rect, 6.0, 6.0);
        let bg = ctx.create_solid_brush(argb_to_colorf(pal.layer_strong))?;
        let border = ctx.create_solid_brush(colorf_alpha(primary_color, 0.32))?;
        ctx.fill_rounded_rect(&rr, &bg);
        ctx.draw_rounded_rect(&rr, &border, 1.0);

        let inner = Rect::from_xywh(
            plot_rect.left + 2.0,
            plot_rect.top + 2.0,
            (plot_rect.width() - 4.0).max(4.0),
            (plot_rect.height() - 4.0).max(4.0),
        );

        let win_end = clock.borrow().display_now_ms();
        draw_timed_series(
            ctx,
            inner,
            &primary,
            secondary.as_ref().as_deref(),
            win_end,
            span_ms,
            max_val,
            primary_color,
            secondary_color,
            secondary_dashed,
            pal.stroke_strong,
            true,
            1.75,
        )?;

        // Optional dual-axis label on right edge inside plot (e.g. °C for History)
        if let Some(ref sec_lbl) = secondary_right_label {
            ctx.draw_text(
                sec_lbl,
                &right_mono_fmt,
                &Rect::from_xywh(inner.right - 64.0, inner.top + 4.0, 60.0, 16.0),
                &secondary_brush,
            );
        }

        // Hover crosshair + riding dot + Fluent readout tooltip
        if let Some(hx) = *hover_x_draw.borrow()
            && hx >= inner.left
            && hx <= inner.right
            && !primary.is_empty()
        {
            let frac = ((hx - inner.left) / inner.width().max(1.0)).clamp(0.0, 1.0) as f64;
            let eff_end = if win_end > 0.0 {
                win_end
            } else {
                primary.last().map(|(t, _)| *t).unwrap_or(0.0)
            };
            let target_ts = (eff_end - span_ms) + frac * span_ms;
            let ago_s = ((eff_end - target_ts) / 1000.0).max(0.0);

            if let Some(&(sample_ts, Some(val))) = primary
                .iter()
                .filter(|(_, v)| v.is_some())
                .min_by(|(t1, _), (t2, _)| {
                    (t1 - target_ts)
                        .abs()
                        .total_cmp(&(t2 - target_ts).abs())
                })
                && (sample_ts - target_ts).abs() <= span_ms * 0.12
            {
                let hair_brush = ctx.create_solid_brush(colorf_alpha(pal.ink2, 0.45))?;
                ctx.draw_line(
                    Vector2::new(hx, inner.top),
                    Vector2::new(hx, inner.bottom),
                    &hair_brush,
                    1.0,
                );
                let y_norm = (val / max_val.max(1e-3)).clamp(0.0, 1.0) as f32;
                let dot_y = inner.bottom - 1.5 - y_norm * (inner.height() - 3.0);
                let dot = Ellipse::new(Vector2::new(hx, dot_y), 4.0, 4.0);
                ctx.fill_ellipse(&dot, &primary_brush);
                ctx.draw_ellipse(&dot, &ink_brush, 1.0);

                let tip_text = format!("{ago_s:.1}s ago · {val:.1}{value_suffix}");
                let tip_w = (tip_text.len() as f32 * 7.2 + 16.0).min(inner.width() - 8.0);
                let tip_x = if hx + tip_w + 10.0 <= inner.right {
                    hx + 8.0
                } else {
                    (hx - tip_w - 8.0).max(inner.left + 4.0)
                };
                let tip_y = (dot_y - 26.0).max(inner.top + 4.0);
                let tip_rect = Rect::from_xywh(tip_x, tip_y, tip_w, 22.0);
                let tip_bg = ctx.create_solid_brush(argb_to_colorf(pal.flyout))?;
                let tip_border = ctx.create_solid_brush(argb_to_colorf(pal.stroke_strong))?;
                let tip_rr = RoundedRect::new(tip_rect, 4.0, 4.0);
                ctx.fill_rounded_rect(&tip_rr, &tip_bg);
                ctx.draw_rounded_rect(&tip_rr, &tip_border, 1.0);
                ctx.draw_text(
                    &tip_text,
                    &tip_fmt,
                    &Rect::from_xywh(tip_x + 8.0, tip_y + 3.0, tip_w - 16.0, 16.0),
                    &ink_brush,
                );
            }
        }

        // Bottom time axis (`60 seconds` left, `0` right)
        let axis_y = plot_rect.bottom + 3.0;
        ctx.draw_text(
            &bottom_left_label,
            &left_mono_fmt,
            &Rect::from_xywh(2.0, axis_y, 140.0, 15.0),
            &ink3_brush,
        );
        ctx.draw_text(
            &bottom_right_label,
            &right_mono_fmt,
            &Rect::from_xywh(w - 120.0, axis_y, 118.0, 15.0),
            &ink3_brush,
        );

        // Series legend below axis (`— Total   -- Kernel time`)
        if let Some(ref p_lbl) = primary_legend {
            let leg_y = axis_y + 17.0;
            ctx.draw_line(
                Vector2::new(4.0, leg_y + 7.0),
                Vector2::new(18.0, leg_y + 7.0),
                &primary_brush,
                2.0,
            );
            ctx.draw_text(
                p_lbl,
                &label_fmt,
                &Rect::from_xywh(24.0, leg_y, 110.0, 16.0),
                &ink2_brush,
            );
            if let Some(ref s_lbl) = secondary_legend {
                let sx = 120.0_f32;
                ctx.draw_line(
                    Vector2::new(sx, leg_y + 7.0),
                    Vector2::new(sx + 6.0, leg_y + 7.0),
                    &secondary_brush,
                    2.0,
                );
                ctx.draw_line(
                    Vector2::new(sx + 9.0, leg_y + 7.0),
                    Vector2::new(sx + 15.0, leg_y + 7.0),
                    &secondary_brush,
                    2.0,
                );
                ctx.draw_text(
                    s_lbl,
                    &label_fmt,
                    &Rect::from_xywh(sx + 20.0, leg_y, 140.0, 16.0),
                    &ink2_brush,
                );
            }
        }

        Ok(())
    });

    Border::new()
        .on_pointer_moved(RoutedCallback::new(move |ev: PointerEventInfo| {
            *hover_move.borrow_mut() = Some(ev.x as f32);
            inv_move.invalidate();
            false
        }))
        .on_pointer_exited(RoutedCallback::new(move |_: PointerEventInfo| {
            *hover_exit.borrow_mut() = None;
            inv_exit.invalidate();
            false
        }))
        .content(canvas_view)
        .into()
}

/// Multi-core logical processor grid canvas (60fps sliding-window per core).
#[derive(Clone)]
pub struct CoreTile {
    pub label: String,
    pub series: Vec<(f64, Option<f64>)>,
    pub color: u32,
}

pub fn logical_cores_canvas(
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    tiles: Vec<CoreTile>,
    pal: Palette,
) -> View {
    let tiles = Rc::new(tiles);
    let label_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 10.5).with_word_wrapping(WordWrapping::NoWrap),
    );

    canvas_invalidated(invalidator, move |ctx: &DrawContext<'_>| {
        ctx.clear(argb_to_colorf(pal.window_bg));
        let n = tiles.len();
        if n == 0 || ctx.width < 40.0 || ctx.height < 40.0 {
            return Ok(());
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
        let gap = 6.0_f32;
        let cell_w = ((ctx.width - gap * (cols as f32 - 1.0)) / cols as f32).max(24.0);
        let cell_h = ((ctx.height - gap * (rows as f32 - 1.0)) / rows as f32).max(24.0);

        let bg = ctx.create_solid_brush(argb_to_colorf(pal.layer_strong))?;
        let ink2 = ctx.create_solid_brush(argb_to_colorf(pal.ink2))?;
        let win_end = clock.borrow().display_now_ms();

        for (i, tile) in tiles.iter().enumerate() {
            let c = i % cols;
            let r = i / cols;
            let x = c as f32 * (cell_w + gap);
            let y = r as f32 * (cell_h + gap);
            let rr = RoundedRect::new(Rect::from_xywh(x, y, cell_w, cell_h), 5.0, 5.0);
            let border = ctx.create_solid_brush(colorf_alpha(tile.color, 0.30))?;
            ctx.fill_rounded_rect(&rr, &bg);
            ctx.draw_rounded_rect(&rr, &border, 1.0);

            let head_h = 16.0_f32;
            let head_clip = Rect::from_xywh(x + 4.0, y + 2.0, (cell_w - 8.0).max(4.0), head_h);
            ctx.with_clip(&head_clip, || {
                ctx.draw_text(&tile.label, &label_fmt, &head_clip, &ink2);
            });

            if cell_h > head_h + 8.0 {
                let plot = Rect::from_xywh(
                    x + 2.0,
                    y + head_h + 2.0,
                    (cell_w - 4.0).max(4.0),
                    (cell_h - head_h - 4.0).max(4.0),
                );
                draw_timed_series(
                    ctx,
                    plot,
                    &tile.series,
                    None,
                    win_end,
                    DEFAULT_SPAN_MS,
                    100.0,
                    tile.color,
                    tile.color,
                    false,
                    pal.stroke,
                    false,
                    1.3,
                )?;
            }
        }
        Ok(())
    })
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

/// Single shared `windows-canvas` drawing ALL Performance device rail sparklines in one SwapChainPanel
/// (replaces 8-10 concurrent per-row SwapChainPanels to dramatically cut GPU & memory overhead).
pub fn rail_sparklines_canvas(
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    items: Vec<RailSparklineItem>,
    row_stride: f32,
    spark_h: f32,
    pal: Palette,
) -> View {
    let items = Rc::new(items);
    canvas_invalidated(invalidator, move |ctx: &DrawContext<'_>| {
        // Composite pal.layer over pal.window_bg to match the left rail background seamlessly.
        let win_bg = argb_to_colorf(pal.window_bg);
        let rail_ov = argb_to_colorf(pal.layer);
        let rail_bg = ColorF::new(
            win_bg.r * (1.0 - rail_ov.a) + rail_ov.r * rail_ov.a,
            win_bg.g * (1.0 - rail_ov.a) + rail_ov.g * rail_ov.a,
            win_bg.b * (1.0 - rail_ov.a) + rail_ov.b * rail_ov.a,
            1.0,
        );
        let card_ov = argb_to_colorf(pal.layer_strong);
        let card_bg = ColorF::new(
            win_bg.r * (1.0 - card_ov.a) + card_ov.r * card_ov.a,
            win_bg.g * (1.0 - card_ov.a) + card_ov.g * card_ov.a,
            win_bg.b * (1.0 - card_ov.a) + card_ov.b * card_ov.a,
            1.0,
        );
        ctx.clear(rail_bg);

        let w = ctx.width;
        if w < 10.0 || items.is_empty() {
            return Ok(());
        }
        let card_brush = ctx.create_solid_brush(card_bg)?;
        let win_end = clock.borrow().display_now_ms();
        let pad_y = ((row_stride - spark_h) * 0.5).max(1.0);

        for (idx, item) in items.iter().enumerate() {
            let y = idx as f32 * row_stride + pad_y;
            let rect = Rect::from_xywh(1.0, y, (w - 2.0).max(4.0), spark_h.max(8.0));
            let rr = RoundedRect::new(rect, 4.0, 4.0);
            ctx.fill_rounded_rect(&rr, &card_brush);
            let border_alpha = if item.selected { 0.60 } else { 0.35 };
            let border = ctx.create_solid_brush(colorf_alpha(item.color, border_alpha))?;
            ctx.draw_rounded_rect(&rr, &border, 1.0);
            draw_timed_series(
                ctx,
                rect,
                &item.points,
                None,
                win_end,
                DEFAULT_SPAN_MS,
                item.max_val,
                item.color,
                item.color,
                false,
                pal.stroke,
                false,
                1.35,
            )?;
        }
        Ok(())
    })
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
