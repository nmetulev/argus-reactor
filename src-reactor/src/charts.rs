//! Hardware-accelerated Direct2D/DirectWrite visuals via `windows-canvas`:
//! - Airy 92px Vitals summary strip matching `src-gpui/src/frontend/pages/vitals.rs`:
//!   full-width 60fps monotone cubic Bezier curves with vertical gradient fill + horizontal
//!   left-side `curve_fade` under KPI text, colored resource dot, bold KPI figure,
//!   right-aligned ceiling (`100%`), and 2-line secondary stats.
//! - Process distribution Treemap using `argus_view_logic::treemap::squarify` (4 modes).

use std::cell::RefCell;
use std::rc::Rc;

use argus_core::Snapshot;
use argus_view_logic::model::{Row, SeriesKey, Timeline};
use argus_view_logic::treemap::{self, Item as TreemapItem};
use argus_view_logic::units::{ByteUnit, ByteUnitExt};
use argus_view_logic::views::TreemapMode;
use windows_canvas::*;
use windows_reactor::View;
use windows_text::{FontWeight, TextAlignment, TextFormat, WordWrapping};

use crate::i18n;
use crate::perf_charts::{DEFAULT_SPAN_MS, GlideClock, colorf_alpha, draw_timed_series};
use crate::theme::{Palette, argb_to_colorf};

#[derive(Clone)]
struct VitalCard {
    title: String,
    headline: String,
    ceiling: String,
    detail_line1: String,
    detail_line2: String,
    points: Vec<(f64, Option<f64>)>,
    max_val: f64,
    accent: u32,
}

pub fn vitals_strip(
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    snapshot: &Snapshot,
    timeline: &Timeline,
    unit: ByteUnit,
    pal: Palette,
) -> View {
    let sys = &snapshot.system;
    let hw = &snapshot.hardware;

    let series_pts = |key: &SeriesKey| -> Vec<(f64, Option<f64>)> {
        timeline.points(key).unwrap_or_default()
    };

    let cpu_pts = series_pts(&SeriesKey::SystemCpu);
    let mem_pts = series_pts(&SeriesKey::SystemMemUsed);
    let mem_pct = if sys.mem_total > 0 {
        (sys.mem_used as f64 / sys.mem_total as f64) * 100.0
    } else {
        0.0
    };

    let disk_read = hw.disks.iter().filter_map(|d| d.read).sum::<u64>();
    let disk_write = hw.disks.iter().filter_map(|d| d.write).sum::<u64>();
    let disk_bps = disk_read + disk_write;
    let disk_pts = series_pts(&SeriesKey::TotalsDisk);
    let disk_max = disk_pts
        .iter()
        .filter_map(|(_, v)| *v)
        .fold(10.0 * 1024.0 * 1024.0, f64::max);

    let net_rx = hw.nics.iter().map(|n| n.rx).sum::<u64>();
    let net_tx = hw.nics.iter().map(|n| n.tx).sum::<u64>();
    let net_bps = net_rx + net_tx;
    let net_pts = series_pts(&SeriesKey::TotalsNetwork);
    let net_max = net_pts
        .iter()
        .filter_map(|(_, v)| *v)
        .fold(1024.0 * 1024.0, f64::max);

    let gpu_pct = hw.gpus.first().map(|g| g.util as f64).unwrap_or(0.0);
    let gpu_pts = series_pts(&SeriesKey::TotalsGpu);
    let gpu_vram = hw
        .gpus
        .first()
        .map(|g| {
            format!(
                "{} / {}",
                unit.memory(g.dedicated_used as f64),
                unit.memory(g.info.dedicated_total as f64)
            )
        })
        .unwrap_or_else(|| "—".into());

    let cpu_ghz = hw
        .cpu_mhz
        .map(|m| format!("{:.2} GHz", m as f64 / 1000.0))
        .unwrap_or_else(|| format!("{} {}", sys.logical_cpus, i18n::t("performance.cpu.cores")));

    let mut cards_vec = vec![
        VitalCard {
            title: i18n::t("common.resource.cpu"),
            headline: format!("{:.1}%", sys.cpu),
            ceiling: "100%".into(),
            detail_line1: cpu_ghz,
            detail_line2: format!("{} {}", sys.process_count, i18n::t("shell.page.processes")),
            points: cpu_pts,
            max_val: 100.0,
            accent: pal.cpu,
        },
        VitalCard {
            title: i18n::t("common.resource.memory"),
            headline: format!("{mem_pct:.0}%"),
            ceiling: "100%".into(),
            detail_line1: format!(
                "{} / {}",
                unit.memory(sys.mem_used as f64),
                unit.memory(sys.mem_total as f64)
            ),
            detail_line2: format!(
                "{} {}",
                i18n::t("shell.status.cached"),
                unit.memory(sys.cached as f64)
            ),
            points: mem_pts,
            max_val: (sys.mem_total as f64).max(1.0),
            accent: pal.mem,
        },
        VitalCard {
            title: i18n::t("common.resource.disk"),
            headline: unit.rate(disk_bps as f64),
            ceiling: unit.rate(disk_max),
            detail_line1: format!("R: {}", unit.rate(disk_read as f64)),
            detail_line2: format!("W: {}", unit.rate(disk_write as f64)),
            points: disk_pts,
            max_val: disk_max,
            accent: pal.io,
        },
        VitalCard {
            title: i18n::t("common.resource.network"),
            headline: unit.rate(net_bps as f64),
            ceiling: unit.rate(net_max),
            detail_line1: format!("↓ {}", unit.rate(net_rx as f64)),
            detail_line2: format!("↑ {}", unit.rate(net_tx as f64)),
            points: net_pts,
            max_val: net_max,
            accent: pal.net,
        },
    ];
    if !hw.gpus.is_empty() {
        cards_vec.push(VitalCard {
            title: i18n::t("common.resource.gpu"),
            headline: format!("{gpu_pct:.1}%"),
            ceiling: "100%".into(),
            detail_line1: gpu_vram,
            detail_line2: hw
                .gpus
                .first()
                .and_then(|g| g.temperature.map(|t| format!("{t:.0} °C")))
                .unwrap_or_default(),
            points: gpu_pts,
            max_val: 100.0,
            accent: pal.gpu,
        });
    }
    let cards = Rc::new(cards_vec);

    let title_fmt = Rc::new(
        TextFormat::new("Segoe UI Variable Text", 11.5)
            .with_weight(FontWeight::SEMI_BOLD)
            .with_word_wrapping(WordWrapping::NoWrap),
    );
    let val_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 19.0)
            .with_weight(FontWeight::SEMI_BOLD)
            .with_word_wrapping(WordWrapping::NoWrap),
    );
    let sub_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 10.5).with_word_wrapping(WordWrapping::NoWrap),
    );
    let ceil_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 10.0)
            .with_alignment(TextAlignment::Trailing)
            .with_word_wrapping(WordWrapping::NoWrap),
    );

    canvas_invalidated(invalidator, move |ctx: &DrawContext<'_>| {
        ctx.clear(argb_to_colorf(pal.window_bg));
        let w = ctx.width;
        let h = ctx.height;
        if w < 80.0 || h < 40.0 {
            return Ok(());
        }
        let n = cards.len() as f32;
        let gap = 8.0_f32;
        let card_w = ((w - gap * (n - 1.0)) / n).max(60.0);

        let bg_brush = ctx.create_solid_brush(argb_to_colorf(pal.layer_strong))?;
        let border_brush = ctx.create_solid_brush(argb_to_colorf(pal.stroke))?;
        let ink_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink))?;
        let ink2_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink2))?;
        let ink3_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink3))?;
        let win_end = clock.borrow().display_now_ms();

        for (i, card) in cards.iter().enumerate() {
            let x = i as f32 * (card_w + gap);
            let card_rect = Rect::from_xywh(x, 0.0, card_w, h);
            let rr = RoundedRect::new(card_rect, 7.0, 7.0);
            ctx.fill_rounded_rect(&rr, &bg_brush);

            // Full-width smooth Bezier sparkline filling the card background
            let plot_rect = Rect::from_xywh(
                x + 2.0,
                18.0,
                (card_w - 4.0).max(12.0),
                (h - 20.0).max(16.0),
            );
            draw_timed_series(
                ctx,
                plot_rect,
                &card.points,
                None,
                win_end,
                DEFAULT_SPAN_MS,
                card.max_val,
                card.accent,
                card.accent,
                false,
                pal.stroke,
                false,
                1.5,
            )?;

            // Horizontal left-side curve_fade scrim so KPI text remains super crisp over the curve
            let fade_w = (card_w * 0.62).max(80.0);
            let fade_stops = [
                GradientStop::new(0.0, colorf_alpha(pal.window_bg, 0.88)),
                GradientStop::new(0.65, colorf_alpha(pal.window_bg, 0.62)),
                GradientStop::new(1.0, colorf_alpha(pal.window_bg, 0.0)),
            ];
            let fade_grad = ctx.create_linear_gradient(
                Vector2::new(x + 1.0, 0.0),
                Vector2::new(x + fade_w, 0.0),
                &fade_stops,
            )?;
            ctx.fill_rect(
                &Rect::from_xywh(x + 1.0, 1.0, fade_w.min(card_w - 2.0), (h - 2.0).max(4.0)),
                &fade_grad,
            );

            // Card border
            ctx.draw_rounded_rect(&rr, &border_brush, 1.0);

            let accent_brush = ctx.create_solid_brush(argb_to_colorf(card.accent))?;
            // Colored resource dot + title
            let dot = Ellipse::new(Vector2::new(x + 14.0, 14.0), 3.5, 3.5);
            ctx.fill_ellipse(&dot, &accent_brush);

            let text_clip = Rect::from_xywh(x + 10.0, 4.0, (card_w - 20.0).max(20.0), (h - 8.0).max(12.0));
            ctx.with_clip(&text_clip, || {
                ctx.draw_text(
                    &card.title,
                    &title_fmt,
                    &Rect::from_xywh(x + 22.0, 6.0, (card_w * 0.55).max(40.0), 16.0),
                    &ink2_brush,
                );
                // Top-right ceiling (`100%`)
                ctx.draw_text(
                    &card.ceiling,
                    &ceil_fmt,
                    &Rect::from_xywh(x + card_w * 0.45, 6.0, (card_w * 0.55 - 10.0).max(20.0), 15.0),
                    &ink3_brush,
                );
                // Bold KPI figure
                ctx.draw_text(
                    &card.headline,
                    &val_fmt,
                    &Rect::from_xywh(x + 10.0, 24.0, (card_w - 20.0).max(20.0), 24.0),
                    &ink_brush,
                );
                // 2-line secondary stats
                ctx.draw_text(
                    &card.detail_line1,
                    &sub_fmt,
                    &Rect::from_xywh(x + 10.0, 52.0, (card_w - 20.0).max(20.0), 15.0),
                    &ink2_brush,
                );
                if !card.detail_line2.is_empty() {
                    ctx.draw_text(
                        &card.detail_line2,
                        &sub_fmt,
                        &Rect::from_xywh(x + 10.0, 67.0, (card_w - 20.0).max(20.0), 15.0),
                        &ink3_brush,
                    );
                }
            });
        }
        Ok(())
    })
}

#[derive(Clone)]
struct TileDraw {
    label: String,
    value_text: String,
    weight: f64,
    color: u32,
}

fn build_tiles(rows: &[Row], for_cpu: bool, unit: ByteUnit, pal: Palette) -> Vec<TileDraw> {
    let colors = [pal.cpu, pal.mem, pal.net, pal.io, pal.gpu, pal.accent];
    let mut raw: Vec<(String, String, f64)> = rows
        .iter()
        .filter(|r| r.section.is_none())
        .filter_map(|r| {
            let w = if for_cpu {
                r.metric(argus_view_logic::columns::ProcessColumn::Cpu)
                    .unwrap_or(0.0)
            } else {
                r.metric(argus_view_logic::columns::ProcessColumn::Mem)
                    .unwrap_or(0.0)
            };
            if w <= 0.0 {
                return None;
            }
            let value_text = if for_cpu {
                format!("{w:.1}%")
            } else {
                unit.memory(w)
            };
            Some((r.title.clone(), value_text, w))
        })
        .collect();

    raw.sort_by(|a, b| b.2.total_cmp(&a.2));
    raw.into_iter()
        .take(36)
        .enumerate()
        .map(|(i, (label, value_text, weight))| TileDraw {
            label,
            value_text,
            weight,
            color: colors[i % colors.len()],
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_treemap_panel(
    ctx: &DrawContext<'_>,
    origin_x: f32,
    origin_y: f32,
    w: f32,
    h: f32,
    heading: &str,
    tiles: &[TileDraw],
    pal: Palette,
    head_fmt: &TextFormat,
    tile_fmt: &TextFormat,
    val_fmt: &TextFormat,
) -> Result<()> {
    let head_h = 22.0_f32;
    let ink_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink))?;
    let ink2_brush = ctx.create_solid_brush(argb_to_colorf(pal.ink2))?;
    ctx.draw_text(
        heading,
        head_fmt,
        &Rect::from_xywh(origin_x + 4.0, origin_y + 2.0, w - 8.0, head_h),
        &ink2_brush,
    );

    let plot_y = origin_y + head_h;
    let plot_h = (h - head_h).max(10.0);
    if tiles.is_empty() || w < 20.0 || plot_h < 20.0 {
        return Ok(());
    }

    let items: Vec<TreemapItem> = tiles
        .iter()
        .enumerate()
        .map(|(id, t)| TreemapItem {
            key: id.to_string(),
            weight: t.weight,
        })
        .collect();
    let placed = treemap::squarify(&items, 0.005);

    for p in placed {
        let Ok(idx) = p.key.parse::<usize>() else {
            continue;
        };
        let Some(tile) = tiles.get(idx) else { continue };
        let rx = origin_x + (p.rect.x as f32) * w + 1.5;
        let ry = plot_y + (p.rect.y as f32) * plot_h + 1.5;
        let rw = ((p.rect.w as f32) * w - 3.0).max(2.0);
        let rh = ((p.rect.h as f32) * plot_h - 3.0).max(2.0);
        let rr = RoundedRect::new(Rect::from_xywh(rx, ry, rw, rh), 4.0, 4.0);
        let fill = ctx.create_solid_brush(colorf_alpha(tile.color, 0.24))?;
        let stroke = ctx.create_solid_brush(colorf_alpha(tile.color, 0.72))?;
        ctx.fill_rounded_rect(&rr, &fill);
        ctx.draw_rounded_rect(&rr, &stroke, 1.0);

        if rw >= 64.0 && rh >= 24.0 {
            let clip_rect = Rect::from_xywh(rx + 4.0, ry + 2.0, rw - 8.0, rh - 4.0);
            let max_chars = ((rw - 12.0) / 7.0).floor().max(3.0) as usize;
            let trimmed_label = truncate_ellipsis(&tile.label, max_chars);
            ctx.with_clip(&clip_rect, || {
                ctx.draw_text(
                    &trimmed_label,
                    tile_fmt,
                    &Rect::from_xywh(rx + 6.0, ry + 4.0, rw - 12.0, 16.0),
                    &ink_brush,
                );
                if rh >= 42.0 {
                    let trimmed_val = truncate_ellipsis(&tile.value_text, max_chars);
                    ctx.draw_text(
                        &trimmed_val,
                        val_fmt,
                        &Rect::from_xywh(rx + 6.0, ry + 21.0, rw - 12.0, 16.0),
                        &ink2_brush,
                    );
                }
            });
        }
    }
    Ok(())
}

fn truncate_ellipsis(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_owned()
    } else if max_chars <= 1 {
        "…".into()
    } else {
        let mut out: String = text.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

pub fn treemap_canvas(rows: &[Row], mode: TreemapMode, unit: ByteUnit, pal: Palette) -> View {
    let cpu_heading = i18n::t("processes.treemap.mode.cpu");
    let mem_heading = i18n::t("processes.treemap.mode.memory");
    let cpu_tiles = Rc::new(build_tiles(rows, true, unit, pal));
    let mem_tiles = Rc::new(build_tiles(rows, false, unit, pal));
    let head_fmt = Rc::new(
        TextFormat::new("Segoe UI Variable Text", 12.0).with_word_wrapping(WordWrapping::NoWrap),
    );
    let tile_fmt = Rc::new(
        TextFormat::new("Segoe UI Variable Text", 11.5).with_word_wrapping(WordWrapping::NoWrap),
    );
    let val_fmt = Rc::new(
        TextFormat::new("Cascadia Mono", 10.5).with_word_wrapping(WordWrapping::NoWrap),
    );

    canvas(move |ctx: &DrawContext<'_>| {
        ctx.clear(argb_to_colorf(pal.window_bg));
        let w = ctx.width;
        let h = ctx.height;
        if w < 40.0 || h < 40.0 {
            return Ok(());
        }
        match mode {
            TreemapMode::Cpu => draw_treemap_panel(
                ctx, 0.0, 0.0, w, h, &cpu_heading, &cpu_tiles, pal, &head_fmt, &tile_fmt, &val_fmt,
            )?,
            TreemapMode::Memory => draw_treemap_panel(
                ctx, 0.0, 0.0, w, h, &mem_heading, &mem_tiles, pal, &head_fmt, &tile_fmt, &val_fmt,
            )?,
            TreemapMode::SideBySide => {
                let half = (w - 10.0) * 0.5;
                draw_treemap_panel(
                    ctx, 0.0, 0.0, half, h, &cpu_heading, &cpu_tiles, pal, &head_fmt, &tile_fmt,
                    &val_fmt,
                )?;
                draw_treemap_panel(
                    ctx, half + 10.0, 0.0, half, h, &mem_heading, &mem_tiles, pal, &head_fmt,
                    &tile_fmt, &val_fmt,
                )?;
            }
            TreemapMode::Stacked => {
                let half = (h - 10.0) * 0.5;
                draw_treemap_panel(
                    ctx, 0.0, 0.0, w, half, &cpu_heading, &cpu_tiles, pal, &head_fmt, &tile_fmt,
                    &val_fmt,
                )?;
                draw_treemap_panel(
                    ctx, 0.0, half + 10.0, w, half, &mem_heading, &mem_tiles, pal, &head_fmt,
                    &tile_fmt, &val_fmt,
                )?;
            }
        }
        Ok(())
    })
}
