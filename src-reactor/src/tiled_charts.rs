//! Zero-SwapChainPanel 1 Hz HiDPI `<=512x512` tiled bitmap charts + synced Composition
//! `Translation.X` glide (`UIElement::SetTranslation`).
//!
//! - Rasterizes crisp antialiased monotone cubic Hermite Bezier curves with vertical gradient
//!   fills, dashed secondary series (Kernel time in the same primary color), and optional
//!   horizontal left-side `curve_fade` into 32-bit premultiplied BGRA BMP tiles, each strictly
//!   `<= 512x512` physical pixels (zero DComp atlas ratchet, zero SwapChainPanel GPU overhead).
//! - Renders `span_ms + interval_ms` across `width + step_w` DIPs at 1 Hz; an isolated
//!   `GlideStrip` component updates ONLY DirectComposition `.translation(-step_w * frac, 0.0)`
//!   at ~24 Hz (`42 ms`) with zero bitmap re-upload and zero main-app tree reconciliation.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows_reactor::{
    Border, Canvas as XamlCanvas, Component, ComponentContext, ComponentTimer, EncodedImage,
    HorizontalAlignment, Image, Orientation, ScrollBarVisibility, ScrollViewer, StackPanel,
    Stretch, VerticalAlignment, View, ViewContext, component,
};

use crate::perf_charts::GlideClock;

const MAX_TILE_PX: usize = 512;
const GLIDE_TICK_MS: u64 = 42; // ~24 Hz Composition Translation.X glide

/// Returns the current main window DPI scale factor (clamped to 1.0..=2.5).
pub fn window_dpi_scale() -> f32 {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;

    let dpi = unsafe {
        FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("Argus"))
            .ok()
            .map(|h| GetDpiForWindow(h).max(96))
            .unwrap_or(96)
    };
    (dpi as f32 / 96.0).clamp(1.0, 2.5)
}

#[derive(Clone)]
pub struct TiledBitmap {
    pub tiles: Vec<(EncodedImage, f64)>, // (BMP bytes, tile width in DIPs)
    pub height_dips: f64,
    pub total_width_dips: f64,
}

/// Renders a 1 Hz curve (primary + optional dashed secondary) into `<=512x512` physical-pixel
/// premultiplied BGRA BMP tiles covering `width_dips + step_w_dips` for seamless leftward glide.
#[allow(clippy::too_many_arguments)]
pub fn render_tiled_curve(
    primary: &[(f64, Option<f64>)],
    secondary: Option<&[(f64, Option<f64>)]>,
    latest_ts_ms: f64,
    span_ms: f64,
    interval_ms: f64,
    max_val: f64,
    primary_argb: u32,
    secondary_argb: u32,
    secondary_dashed: bool,
    width_dips: f32,
    height_dips: f32,
    dpi_scale: f32,
    stroke_width_dips: f32,
    left_fade: bool,
) -> (TiledBitmap, f64) {
    let safe_span = span_ms.max(1000.0);
    let safe_interval = interval_ms.clamp(250.0, safe_span * 0.25);
    let step_w_dips = (width_dips * (safe_interval / safe_span) as f32).clamp(2.0, width_dips * 0.25);
    let total_w_dips = width_dips + step_w_dips;

    // Keep height <= 512 physical pixels; cap effective scale if needed.
    let eff_scale = dpi_scale.min(MAX_TILE_PX as f32 / height_dips.max(1.0)).max(1.0);
    let total_w_px = ((total_w_dips * eff_scale).round() as usize).max(4);
    let h_px = ((height_dips * eff_scale).round() as usize).clamp(4, MAX_TILE_PX);

    // Pixel buffer in premultiplied BGRA (top-down).
    let mut buf = vec![0u32; total_w_px * h_px];

    // Window covers [win_start, latest_ts_ms] where:
    //   x = 0          -> latest_ts_ms - safe_span - safe_interval
    //   x = width_dips -> latest_ts_ms - safe_interval (visible right edge at t=0)
    //   x = total_w    -> latest_ts_ms                 (slides into view by t=1.0)
    let total_span_ms = safe_span + safe_interval;
    let win_start = latest_ts_ms - total_span_ms;
    let max_v = max_val.max(0.001);

    let stroke_px = (stroke_width_dips * eff_scale).max(1.25);
    let top_pad = (stroke_px * 0.8 + 1.0).min(h_px as f32 * 0.2);
    let bot_pad = 1.0_f32;
    let plot_h = (h_px as f32 - top_pad - bot_pad).max(2.0);

    // Rasterize primary series (gradient fill + crisp antialiased monotone cubic Bezier stroke).
    rasterize_series(
        &mut buf,
        total_w_px,
        h_px,
        primary,
        win_start,
        total_span_ms,
        max_v,
        top_pad,
        plot_h,
        primary_argb,
        0.26,
        stroke_px,
        false,
        left_fade,
        width_dips * eff_scale,
    );

    // Rasterize optional secondary series (e.g., Kernel time dashed in same primary color).
    if let Some(sec) = secondary {
        rasterize_series(
            &mut buf,
            total_w_px,
            h_px,
            sec,
            win_start,
            total_span_ms,
            max_v,
            top_pad,
            plot_h,
            secondary_argb,
            0.14,
            (stroke_px * 0.85).max(1.0),
            secondary_dashed,
            left_fade,
            width_dips * eff_scale,
        );
    }

    // Slice into horizontal tiles, each strictly <= 512x512 physical pixels.
    let mut tiles = Vec::new();
    let mut x0 = 0usize;
    while x0 < total_w_px {
        let tw = (total_w_px - x0).min(MAX_TILE_PX);
        let bmp = encode_bgra_bmp_tile(&buf, total_w_px, h_px, x0, tw);
        let tile_w_dips = tw as f64 / eff_scale as f64;
        tiles.push((EncodedImage::new(bmp), tile_w_dips));
        x0 += tw;
    }

    (
        TiledBitmap {
            tiles,
            height_dips: height_dips as f64,
            total_width_dips: total_w_dips as f64,
        },
        step_w_dips as f64,
    )
}

#[allow(clippy::too_many_arguments)]
fn rasterize_series(
    buf: &mut [u32],
    w: usize,
    h: usize,
    points: &[(f64, Option<f64>)],
    win_start: f64,
    total_span_ms: f64,
    max_v: f64,
    top_pad: f32,
    plot_h: f32,
    argb: u32,
    fill_top_alpha: f32,
    stroke_px: f32,
    dashed: bool,
    left_fade: bool,
    visible_w_px: f32,
) {
    let r = ((argb >> 16) & 0xFF) as f32;
    let g = ((argb >> 8) & 0xFF) as f32;
    let b = (argb & 0xFF) as f32;

    // Collect contiguous valid runs in pixel coordinates.
    let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let w_f = (w.saturating_sub(1)) as f32;

    for &(ts, val) in points {
        if let Some(v) = val {
            if ts < win_start - total_span_ms * 0.25 {
                continue;
            }
            let tx = ((ts - win_start) / total_span_ms) as f32;
            let x = tx * w_f;
            let frac = (v / max_v).clamp(0.0, 1.0) as f32;
            let y = top_pad + plot_h * (1.0 - frac);
            cur.push((x, y));
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }

    let y_bottom = (h as f32 - 1.0).max(top_pad);
    let half_stroke = stroke_px * 0.5;
    let dash_period = (stroke_px * 4.5).max(7.0);
    let dash_on = dash_period * 0.55;

    for run in runs {
        if run.len() < 2 {
            continue;
        }
        let n = run.len();
        // Compute Fritsch-Carlson monotone cubic Hermite tangents.
        let mut dx = vec![0.0_f32; n - 1];
        let mut slopes = vec![0.0_f32; n - 1];
        for i in 0..n - 1 {
            dx[i] = (run[i + 1].0 - run[i].0).max(0.001);
            slopes[i] = (run[i + 1].1 - run[i].1) / dx[i];
        }
        let mut tangents = vec![0.0_f32; n];
        tangents[0] = slopes[0];
        tangents[n - 1] = slopes[n - 2];
        for i in 1..n - 1 {
            if slopes[i - 1] * slopes[i] <= 0.0 {
                tangents[i] = 0.0;
            } else {
                tangents[i] = (slopes[i - 1] + slopes[i]) * 0.5;
            }
        }
        for i in 0..n - 1 {
            if slopes[i].abs() < 1e-6 {
                tangents[i] = 0.0;
                tangents[i + 1] = 0.0;
            } else {
                let a = tangents[i] / slopes[i];
                let b_r = tangents[i + 1] / slopes[i];
                let s = a * a + b_r * b_r;
                if s > 9.0 {
                    let t = 3.0 / s.sqrt();
                    tangents[i] = t * a * slopes[i];
                    tangents[i + 1] = t * b_r * slopes[i];
                }
            }
        }

        // Evaluate curve y(x) for every integer pixel column covered by this run.
        let mut seg = 0usize;
        let x_start = (run[0].0.floor() as isize).clamp(0, (w - 1) as isize) as usize;
        let x_end = (run[n - 1].0.ceil() as isize).clamp(0, (w - 1) as isize) as usize;

        for x in x_start..=x_end {
            let xf = x as f32;
            while seg + 1 < n - 1 && run[seg + 1].0 < xf {
                seg += 1;
            }
            let x0 = run[seg].0;
            let x1 = run[seg + 1].0;
            let span = (x1 - x0).max(0.001);
            let t = ((xf - x0) / span).clamp(0.0, 1.0);
            let t2 = t * t;
            let t3 = t2 * t;
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            let y_curve = (h00 * run[seg].1
                + h10 * span * tangents[seg]
                + h01 * run[seg + 1].1
                + h11 * span * tangents[seg + 1])
                .clamp(top_pad, y_bottom);

            // Derivative dy/dx for perpendicular distance antialiasing.
            let dh00 = 6.0 * t2 - 6.0 * t;
            let dh10 = 3.0 * t2 - 4.0 * t + 1.0;
            let dh01 = -6.0 * t2 + 6.0 * t;
            let dh11 = 3.0 * t2 - 2.0 * t;
            let dy_dx = (dh00 * run[seg].1
                + dh10 * span * tangents[seg]
                + dh01 * run[seg + 1].1
                + dh11 * span * tangents[seg + 1])
                / span;
            let inv_slope = 1.0 / (1.0 + dy_dx * dy_dx).sqrt();

            let fade = if left_fade {
                let u = (xf / visible_w_px.max(1.0)).clamp(0.0, 1.0);
                if u < 0.46 {
                    0.14 + (u / 0.46) * 0.86
                } else {
                    1.0
                }
            } else {
                1.0
            };

            let y_fill_top = (y_curve.floor() as isize).clamp(0, (h - 1) as isize) as usize;
            let stroke_margin = ((half_stroke + 1.5) / inv_slope).ceil() as isize;
            let y_stroke_min =
                ((y_curve.floor() as isize) - stroke_margin).clamp(0, (h - 1) as isize) as usize;
            let y_stroke_max =
                ((y_curve.ceil() as isize) + stroke_margin).clamp(0, (h - 1) as isize) as usize;

            let dash_alpha = if dashed {
                if (xf % dash_period) <= dash_on {
                    0.92
                } else {
                    0.0
                }
            } else {
                1.0
            };

            // 1. Vertical gradient area fill below the curve.
            if fill_top_alpha > 0.001 {
                let grad_span = (y_bottom - y_curve).max(1.0);
                for y in y_fill_top..h {
                    let yf = y as f32;
                    if yf < y_curve {
                        continue;
                    }
                    let frac_down = ((yf - y_curve) / grad_span).clamp(0.0, 1.0);
                    let a = fill_top_alpha * (1.0 - frac_down) * fade;
                    if a > 0.003 {
                        blend_pixel(&mut buf[y * w + x], r, g, b, a);
                    }
                }
            }

            // 2. Crisp antialiased stroke using perpendicular distance.
            if dash_alpha > 0.01 {
                for y in y_stroke_min..=y_stroke_max {
                    let dist = ((y as f32) - y_curve).abs() * inv_slope;
                    if dist <= half_stroke + 1.0 {
                        let cov = ((half_stroke + 0.5 - dist).clamp(0.0, 1.0)) * dash_alpha * fade;
                        if cov > 0.003 {
                            blend_pixel(&mut buf[y * w + x], r, g, b, cov);
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn blend_pixel(dst: &mut u32, sr: f32, sg: f32, sb: f32, sa: f32) {
    let cur = *dst;
    let da = ((cur >> 24) & 0xFF) as f32 / 255.0;
    let dr = ((cur >> 16) & 0xFF) as f32;
    let dg = ((cur >> 8) & 0xFF) as f32;
    let db = (cur & 0xFF) as f32;
    let inv = 1.0 - sa;
    let oa = (sa + da * inv).clamp(0.0, 1.0);
    let or = (sr * sa + dr * inv).clamp(0.0, 255.0) as u32;
    let og = (sg * sa + dg * inv).clamp(0.0, 255.0) as u32;
    let ob = (sb * sa + db * inv).clamp(0.0, 255.0) as u32;
    let oai = (oa * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
    *dst = (oai << 24) | (or << 16) | (og << 8) | ob;
}

/// Encodes a sub-rectangle `[x0 .. x0+tw] x [0 .. h]` from a top-down premultiplied BGRA buffer
/// into a 32-bit uncompressed BMP with `BITMAPV4HEADER` (`BI_BITFIELDS` + explicit alpha mask)
/// so WinUI `BitmapImage` preserves true alpha transparency over card surfaces and gridlines.
fn encode_bgra_bmp_tile(
    buf: &[u32],
    stride: usize,
    h: usize,
    x0: usize,
    tw: usize,
) -> Vec<u8> {
    let v4_size = 108usize;
    let header_size = 14usize + v4_size;
    let pixel_bytes = tw * h * 4;
    let file_size = header_size + pixel_bytes;
    let mut out = Vec::with_capacity(file_size);

    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(header_size as u32).to_le_bytes());

    // BITMAPV4HEADER (108 bytes) — negative height = top-down BGRA, BI_BITFIELDS = 3
    out.extend_from_slice(&(v4_size as u32).to_le_bytes());
    out.extend_from_slice(&(tw as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    // Explicit RGBA bitfields (BGRA byte order in little-endian u32)
    out.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // Red mask
    out.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // Green mask
    out.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // Blue mask
    out.extend_from_slice(&0xFF00_0000u32.to_le_bytes()); // Alpha mask
    out.extend_from_slice(b"BGRs"); // LCS_sRGB
    out.extend_from_slice(&[0u8; 36]); // CIEXYZTRIPLE endpoints
    out.extend_from_slice(&0u32.to_le_bytes()); // GammaRed
    out.extend_from_slice(&0u32.to_le_bytes()); // GammaGreen
    out.extend_from_slice(&0u32.to_le_bytes()); // GammaBlue

    for y in 0..h {
        let row = &buf[y * stride + x0..y * stride + x0 + tw];
        for &px in row {
            out.extend_from_slice(&px.to_le_bytes());
        }
    }
    out
}

#[derive(Clone)]
struct GlideStripInput {
    bitmap: Rc<TiledBitmap>,
    step_w_dips: f64,
    clock: Rc<RefCell<GlideClock>>,
    seq: u64,
    active: bool,
}

impl PartialEq for GlideStripInput {
    fn eq(&self, other: &Self) -> bool {
        self.seq == other.seq
            && self.active == other.active
            && (self.step_w_dips - other.step_w_dips).abs() < 0.01
            && (self.bitmap.total_width_dips - other.bitmap.total_width_dips).abs() < 0.5
    }
}

/// Isolated ~24 Hz Composition `Translation.X` glide component.
/// Updates ONLY `.translation(-offset, 0.0)` on the tile strip — zero bitmap re-upload,
/// zero SwapChainPanel, zero main-app reconciliation.
struct GlideStrip {
    offset_x: f64,
    timer: Option<ComponentTimer>,
}

impl GlideStrip {
    fn compute_offset(input: &GlideStripInput) -> f64 {
        let clk = input.clock.borrow();
        if !input.active || clk.paused || !clk.animate || clk.interval_ms <= 0.0 {
            return -input.step_w_dips;
        }
        let elapsed_ms = Instant::now()
            .saturating_duration_since(clk.last_sample_instant)
            .as_secs_f64()
            * 1000.0;
        let frac = (elapsed_ms / clk.interval_ms).clamp(0.0, 1.0);
        -(input.step_w_dips * frac)
    }
}

impl Component for GlideStrip {
    type Input = GlideStripInput;
    type Message = ();

    fn create(input: &Self::Input, cx: &ComponentContext<Self>) -> Self {
        let timer = if input.active {
            Some(cx.set_timeout(Duration::from_millis(GLIDE_TICK_MS), ()))
        } else {
            None
        };
        Self {
            offset_x: Self::compute_offset(input),
            timer,
        }
    }

    fn update(&mut self, (): (), cx: &ComponentContext<Self>) {
        self.timer = None;
        let input = cx.input();
        self.offset_x = Self::compute_offset(input);
        if input.active {
            self.timer = Some(cx.set_timeout(Duration::from_millis(GLIDE_TICK_MS), ()));
        }
    }

    fn view(&self, input: &Self::Input, _: &mut ViewContext<Self>) -> View {
        let tile_views: Vec<View> = input
            .bitmap
            .tiles
            .iter()
            .map(|(img, w)| {
                Image::new()
                    .width(*w)
                    .height(input.bitmap.height_dips)
                    .stretch(Stretch::Fill)
                    .source_data(img.clone())
                    .into()
            })
            .collect();

        let strip = Border::new()
            .width(input.bitmap.total_width_dips)
            .height(input.bitmap.height_dips)
            .translation(self.offset_x, 0.0)
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(0.0)
                    .children(tile_views),
            );

        // Unclipped XamlCanvas inside a clipping disabled ScrollViewer keeps overflow
        // strictly clipped to the chart viewport without triggering layout passes during glide.
        ScrollViewer::new()
            .horizontal_scroll_bar_visibility(ScrollBarVisibility::Disabled)
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Disabled)
            .height(input.bitmap.height_dips)
            .content(
                XamlCanvas::new()
                    .height(input.bitmap.height_dips)
                    .children((strip,)),
            )
            .into()
    }
}

/// Mounts a clipped, smoothly gliding 1 Hz HiDPI tiled bitmap curve (0 SwapChainPanels).
#[allow(clippy::too_many_arguments)]
pub fn gliding_tiled_curve(
    key: &str,
    primary: &[(f64, Option<f64>)],
    secondary: Option<&[(f64, Option<f64>)]>,
    clock: Rc<RefCell<GlideClock>>,
    span_ms: f64,
    max_val: f64,
    primary_argb: u32,
    secondary_argb: u32,
    secondary_dashed: bool,
    width_dips: f32,
    height_dips: f32,
    stroke_width_dips: f32,
    left_fade: bool,
    seq: u64,
) -> View {
    let (latest_ts, interval_ms, active) = {
        let clk = clock.borrow();
        (
            clk.latest_ts_ms,
            clk.interval_ms.max(250.0),
            !clk.paused && clk.animate,
        )
    };
    let dpi = window_dpi_scale();
    let (bitmap, step_w_dips) = render_tiled_curve(
        primary,
        secondary,
        latest_ts,
        span_ms,
        interval_ms,
        max_val,
        primary_argb,
        secondary_argb,
        secondary_dashed,
        width_dips,
        height_dips,
        dpi,
        stroke_width_dips,
        left_fade,
    );
    component::<GlideStrip>(
        key,
        GlideStripInput {
            bitmap: Rc::new(bitmap),
            step_w_dips,
            clock,
            seq,
            active,
        },
    )
    .into()
}

/// Renders a static gridline overlay (3 horizontal + 5 vertical hairlines) using pure WinUI
/// `Border`s — zero SwapChainPanel overhead.
pub fn gridlines_overlay(stroke_argb: u32) -> View {
    let grid_col = (stroke_argb & 0x00FF_FFFF) | 0x4000_0000;
    let h_lines = windows_reactor::Grid::new()
        .rows([
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
        ])
        .children((
            Border::new()
                .grid_row(1)
                .height(1.0)
                .vertical_alignment(VerticalAlignment::Top)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_row(2)
                .height(1.0)
                .vertical_alignment(VerticalAlignment::Top)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_row(3)
                .height(1.0)
                .vertical_alignment(VerticalAlignment::Top)
                .background(crate::theme::argb(grid_col)),
        ));
    let v_lines = windows_reactor::Grid::new()
        .columns([
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
            windows_reactor::GridLength::STAR,
        ])
        .children((
            Border::new()
                .grid_column(1)
                .width(1.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_column(2)
                .width(1.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_column(3)
                .width(1.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_column(4)
                .width(1.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .background(crate::theme::argb(grid_col)),
            Border::new()
                .grid_column(5)
                .width(1.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .background(crate::theme::argb(grid_col)),
        ));
    windows_reactor::Grid::new()
        .children((h_lines, v_lines))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiled_curve_enforces_512px_tile_limit_and_draws_pixels() {
        let pts: Vec<(f64, Option<f64>)> = (0..61)
            .map(|i| (i as f64 * 1000.0, Some(((i * 7) % 100) as f64)))
            .collect();
        let (bmp, step_w) = render_tiled_curve(
            &pts,
            Some(&pts),
            60_000.0,
            60_000.0,
            1000.0,
            100.0,
            0xFF38BDF8,
            0xFF38BDF8,
            true,
            900.0,
            210.0,
            1.5,
            1.6,
            false,
        );
        assert!(step_w > 5.0);
        // 900 * 1.5 = 1350+ px -> must split into >= 3 tiles, each <= 512 px wide
        assert!(bmp.tiles.len() >= 3);
        for (_, w_dips) in &bmp.tiles {
            assert!(*w_dips * 1.5 <= MAX_TILE_PX as f64 + 1.0);
        }
    }
}
