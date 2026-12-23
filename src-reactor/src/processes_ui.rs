//! Full Processes page UI:
//! - Toolbar (4 ProcessView modes, 4 Treemap modes, Expand/Collapse all, Featured, Hide system,
//!   Column chooser, Vitals toggle, Details pane toggle, Export CSV)
//! - Hardware-accelerated Vitals strip & Treemap via `windows-canvas`
//! - Full virtualized `ItemsRepeater` (`VirtualSource::new`) with ZERO `.take(80)` cap,
//!   dynamic columns from the 78-column catalog, heat shading, multi-selection, totals row,
//!   native right-click row & header context menus
//! - Resizable Process Details side sheet

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_view_logic::columns::{Definition, Format, ProcessColumn};
use argus_view_logic::model::{Row, RowKind};
use argus_view_logic::units::ByteUnitExt;
use argus_view_logic::views::{ProcessView, TreemapMode};
use windows_canvas::Invalidator;
use windows_reactor::*;

use crate::charts;
use crate::i18n;
use crate::icons::glyph;
use crate::message::{Message, ResizeTable};
use crate::perf_charts::GlideClock;
use crate::process_icons::ProcessIconCache;
use crate::processes_state::{ProcessesState, column_label, format_cell};
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

#[allow(clippy::too_many_arguments)]
pub fn build_processes_page<C: Component<Message = Message>>(
    state: &ProcessesState,
    snapshot: Option<&Arc<Snapshot>>,
    invalidator: &Invalidator,
    clock: Rc<RefCell<GlideClock>>,
    icon_cache: Rc<RefCell<ProcessIconCache>>,
    more_menu: Menu,
    nav_side: bool,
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

    let toolbar = build_toolbar(state, snap, more_menu, nav_side, pal, cx);

    let vitals_view: View = if state.show_vitals {
        Border::new()
            .grid_row(1)
            .height(92.0)
            .margin(Thickness::new(12.0, 8.0, 12.0, 6.0))
            .content(charts::vitals_strip(
                invalidator,
                clock,
                snap,
                &state.timeline,
                state.byte_unit,
                pal,
            ))
            .into()
    } else {
        Border::new().grid_row(1).height(0.0).into()
    };

    let main_content: View = if state.view_mode == ProcessView::Treemap {
        build_treemap_area(state, pal, cx)
    } else {
        build_table_area(state, snap, icon_cache, pal, cx)
    };

    let body: View = if state.show_details {
        let details = build_details_pane(state, snap, pal, cx);
        Grid::new()
            .grid_row(2)
            .columns([GridLength::STAR, GridLength::Pixel(state.details_width)])
            .children((
                Border::new().grid_column(0).content(main_content),
                Border::new().grid_column(1).content(details),
            ))
            .into()
    } else {
        Border::new().grid_row(2).content(main_content).into()
    };

    Grid::new()
        .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        .children((toolbar, vitals_view, body))
        .into()
}

fn build_toolbar<C: Component<Message = Message>>(
    state: &ProcessesState,
    snap: &Arc<Snapshot>,
    more_menu: Menu,
    nav_side: bool,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let view_btn = |mode: ProcessView, icon_glyph: &str, key: &str, cx: &mut ViewContext<C>| -> View {
        let lbl = i18n::t(key);
        Button::new()
            .automation_name(lbl.clone())
            .style(if state.view_mode == mode {
                ButtonStyle::Accent
            } else {
                ButtonStyle::Subtle
            })
            .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(5.0)
                    .children((
                        FontIcon::new().glyph(icon_glyph).font_size(12.0),
                        TextBlock::new()
                            .text(lbl)
                            .font_family(SANS)
                            .font_size(12.0),
                    )),
            )
            .on_click(cx.message(Message::SetProcessView(mode)))
            .into()
    };

    let left_controls: Vec<View> = vec![
        view_btn(ProcessView::Apps, glyph::APPS, "shell.viewMode.apps.label", cx),
        view_btn(ProcessView::Tree, glyph::TREE, "shell.viewMode.tree.label", cx),
        view_btn(ProcessView::List, glyph::LIST, "shell.viewMode.list.label", cx),
        view_btn(ProcessView::Treemap, glyph::TREEMAP, "shell.viewMode.treemap.label", cx),
    ];

    let mut right_controls: Vec<View> = Vec::new();
    if matches!(state.view_mode, ProcessView::Apps | ProcessView::Tree) {
        right_controls.push(
            Button::new()
                .automation_name(i18n::t("common.expand"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
                .content(FontIcon::new().glyph(glyph::EXPAND_ALL).font_size(12.0))
                .on_click(cx.message(Message::ExpandAll))
                .into(),
        );
        right_controls.push(
            Button::new()
                .automation_name(i18n::t("common.collapse"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
                .content(FontIcon::new().glyph(glyph::COLLAPSE_ALL).font_size(12.0))
                .on_click(cx.message(Message::CollapseAll))
                .into(),
        );
    }

    if !snap.leaks.is_empty() {
        let leak_label = format!("{} ({})", i18n::t("processes.leak.kind.handles"), snap.leaks.len());
        right_controls.push(
            Button::new()
                .automation_name(leak_label.clone())
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children((
                            FontIcon::new().glyph(glyph::WARNING).font_size(12.0),
                            TextBlock::new()
                                .text(leak_label)
                                .font_family(SANS)
                                .font_size(11.5)
                                .foreground(argb(pal.io)),
                        )),
                )
                .on_click(cx.message(Message::OpenInspectorForSelected))
                .into(),
        );
    }

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("processes.featured.title"))
            .style(if state.featured_only {
                ButtonStyle::Accent
            } else {
                ButtonStyle::Subtle
            })
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(
                FontIcon::new()
                    .glyph(if state.featured_only {
                        glyph::STAR_FILLED
                    } else {
                        glyph::STAR
                    })
                    .font_size(12.0),
            )
            .on_click(cx.message(Message::ToggleFeaturedOnly))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(if state.hide_system {
                i18n::t("processes.visibility.show")
            } else {
                i18n::t("processes.visibility.toggle")
            })
            .style(if state.hide_system {
                ButtonStyle::Accent
            } else {
                ButtonStyle::Subtle
            })
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(
                FontIcon::new()
                    .glyph(if state.hide_system {
                        glyph::EYE_OFF
                    } else {
                        glyph::EYE
                    })
                    .font_size(12.0),
            )
            .on_click(cx.message(Message::ToggleHideSystem))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("processes.columns.choose"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(FontIcon::new().glyph(glyph::COLUMNS).font_size(12.0))
            .on_click(cx.message(Message::OpenColumnChooser))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("shell.more.exportCsv"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(FontIcon::new().glyph(glyph::EXPORT).font_size(12.0))
            .on_click(cx.message(Message::ExportCsv))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("shell.details.label"))
            .style(if state.show_details {
                ButtonStyle::Accent
            } else {
                ButtonStyle::Subtle
            })
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(FontIcon::new().glyph(glyph::PANEL_RIGHT).font_size(12.0))
            .on_click(cx.message(Message::ToggleDetails))
            .into(),
    );

    let start_picker_press = cx.message(Message::StartWindowPicker);
    right_controls.push(
        Button::new()
            .automation_name(i18n::t("shell.pickWindow.label"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(0.0, 0.0, 0.0, 0.0))
            .content(
                Border::new()
                    .background(argb(0x0100_0000))
                    .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
                    .on_pointer_pressed(move |_| start_picker_press.call(()))
                    .content(FontIcon::new().glyph("\u{E81D}").font_size(12.0)),
            )
            .on_click(cx.message(Message::StartWindowPicker))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("settings.navigation.title"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(
                FontIcon::new()
                    .glyph(if nav_side {
                        glyph::NAV_TOP
                    } else {
                        glyph::NAV_SIDE
                    })
                    .font_size(12.0),
            )
            .on_click(cx.message(Message::ToggleNavLayout))
            .into(),
    );

    right_controls.push(
        Button::new()
            .automation_name(i18n::t("shell.more.label"))
            .style(ButtonStyle::Subtle)
            .padding(Thickness::new(7.0, 4.0, 7.0, 4.0))
            .content(FontIcon::new().glyph(glyph::MORE).font_size(12.0))
            .menu(more_menu),
    );

    Border::new()
        .grid_row(0)
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(12.0, 6.0, 12.0, 6.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children(left_controls),
                    Border::new().grid_column(1),
                    StackPanel::new()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children(right_controls),
                )),
        )
        .into()
}

fn build_treemap_area<C: Component<Message = Message>>(
    state: &ProcessesState,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let modes = [
        (TreemapMode::Cpu, "processes.treemap.mode.cpu"),
        (TreemapMode::Memory, "processes.treemap.mode.memory"),
        (TreemapMode::SideBySide, "processes.treemap.mode.sideBySide"),
        (TreemapMode::Stacked, "processes.treemap.mode.stacked"),
    ];
    let mode_btns: Vec<View> = modes
        .into_iter()
        .map(|(m, key)| {
            let lbl = i18n::t(key);
            Button::new()
                .automation_name(lbl.clone())
                .style(if state.treemap_mode == m {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Subtle
                })
                .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                .content(lbl)
                .on_click(cx.message(Message::SetTreemapMode(m)))
                .into()
        })
        .collect();

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            StackPanel::new()
                .grid_row(0)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .margin(Thickness::new(12.0, 6.0, 12.0, 4.0))
                .children(mode_btns),
            Border::new()
                .grid_row(1)
                .margin(Thickness::new(12.0, 4.0, 12.0, 8.0))
                .padding(Thickness::new(8.0, 8.0, 8.0, 8.0))
                .background(argb(pal.layer))
                .border_brush(argb(pal.stroke))
                .border_thickness(1.0)
                .corner_radius(8.0)
                .content(charts::treemap_canvas(
                    &state.rows,
                    state.treemap_mode,
                    state.byte_unit,
                    pal,
                )),
        ))
        .into()
}

const DEFAULT_NAME_COL_WIDTH: f64 = 300.0;

fn col_width_for(def: &'static Definition, state: &ProcessesState) -> f64 {
    if let Some(&w) = state.col_widths.get(def.key) {
        return w;
    }
    if def.col == ProcessColumn::Name {
        state
            .columns
            .set_width(def.key)
            .map(f64::from)
            .unwrap_or(DEFAULT_NAME_COL_WIDTH)
            .clamp(140.0, 700.0)
    } else {
        state
            .columns
            .set_width(def.key)
            .unwrap_or(def.width)
            .max(64.0) as f64
    }
}

fn col_lengths(defs: &[&'static Definition], state: &ProcessesState) -> (Vec<GridLength>, Vec<f64>) {
    let widths: Vec<f64> = defs.iter().map(|d| col_width_for(d, state)).collect();
    // Explicit pixel width per data column + trailing 1* filler so rows stretch edge-to-edge
    // flush-left with zero centering, zero delayed reflow, and zero jumping on 1 Hz ticks.
    let mut lengths: Vec<GridLength> = widths.iter().map(|&w| GridLength::Pixel(w)).collect();
    lengths.push(GridLength::STAR);
    (lengths, widths)
}

fn is_right_aligned(format: Format) -> bool {
    !matches!(format, Format::Name | Format::Text | Format::Boolean)
}

fn build_table_area<C: Component<Message = Message>>(
    state: &ProcessesState,
    snap: &Arc<Snapshot>,
    icon_cache: Rc<RefCell<ProcessIconCache>>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let defs = state.visible_columns(Some(snap));
    let (lengths, col_widths) = col_lengths(&defs, state);

    // Header row with live summary totals above column names (matching GPUI) + sort buttons + context menu.
    let sys = &snap.system;
    let hw = &snap.hardware;
    let mem_pct = if sys.mem_total > 0 {
        (sys.mem_used as f64 / sys.mem_total as f64) * 100.0
    } else {
        0.0
    };
    let disk_bps: u64 = hw
        .disks
        .iter()
        .map(|d| d.read.unwrap_or(0) + d.write.unwrap_or(0))
        .sum();
    let net_bps: u64 = hw.nics.iter().map(|n| n.rx + n.tx).sum();

    let header_cells: Vec<View> = defs
        .iter()
        .enumerate()
        .map(|(idx, def)| {
            let col = def.col;
            let right = is_right_aligned(def.format);
            let lbl = column_label(col);
            let arrow = if state.sort_col == col {
                if state.sort_desc { " ▼" } else { " ▲" }
            } else {
                ""
            };
            let summary_val: Option<(String, u32)> = match col {
                ProcessColumn::Name => Some((
                    format!("{} {}", sys.process_count, i18n::t("shell.page.processes")),
                    pal.ink2,
                )),
                ProcessColumn::Cpu => Some((format!("{:.1}%", sys.cpu), pal.cpu)),
                ProcessColumn::Mem | ProcessColumn::WorkingSet => {
                    Some((format!("{mem_pct:.0}%"), pal.mem))
                }
                ProcessColumn::Io => Some((state.byte_unit.rate(disk_bps as f64), pal.io)),
                ProcessColumn::Net => Some((state.byte_unit.rate(net_bps as f64), pal.net)),
                _ => None,
            };
            let header_menu = Menu::new(
                [
                    MenuItem::item("sort-desc", format!("{lbl} ▼")),
                    MenuItem::item("sort-asc", format!("{lbl} ▲")),
                    MenuItem::separator("sep1"),
                    MenuItem::item("choose-columns", i18n::t("processes.columns.choose")),
                    MenuItem::item("reset-columns", i18n::t("processes.columns.reset")),
                ],
                cx.callback(move |action: Key| Message::HeaderMenuAction {
                    col,
                    action: action.as_str().unwrap_or("").to_owned(),
                }),
            );
            let btn_content: View = if let Some((sum_txt, sum_col)) = summary_val {
                StackPanel::new()
                    .spacing(1.0)
                    .horizontal_alignment(if right {
                        HorizontalAlignment::Right
                    } else {
                        HorizontalAlignment::Left
                    })
                    .children((
                        TextBlock::new()
                            .text(sum_txt)
                            .font_family(MONO)
                            .font_size(11.5)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .foreground(argb(sum_col))
                            .horizontal_alignment(if right {
                                HorizontalAlignment::Right
                            } else {
                                HorizontalAlignment::Left
                            }),
                        TextBlock::new()
                            .text(format!("{lbl}{arrow}"))
                            .font_family(SANS)
                            .font_size(11.5)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .foreground(argb(if state.sort_col == col {
                                pal.accent
                            } else {
                                pal.ink3
                            }))
                            .horizontal_alignment(if right {
                                HorizontalAlignment::Right
                            } else {
                                HorizontalAlignment::Left
                            }),
                    ))
                    .into()
            } else {
                TextBlock::new()
                    .text(format!("{lbl}{arrow}"))
                    .font_family(SANS)
                    .font_size(11.5)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .foreground(argb(if state.sort_col == col {
                        pal.accent
                    } else {
                        pal.ink3
                    }))
                    .vertical_alignment(VerticalAlignment::Bottom)
                    .into()
            };
            let cur_w = col_widths[idx];
            let (min_w, max_w) = if col == ProcessColumn::Name {
                (140.0, 700.0)
            } else {
                (56.0, 340.0)
            };
            let key_str = def.key.to_owned();
            let resize_cb = cx.callback(move |_: PointerEventInfo| Message::BeginColResize {
                table: ResizeTable::Processes,
                key: key_str.clone(),
                start_width: cur_w,
                min_w,
                max_w,
            });
            let resize_grip = Border::new()
                .grid_column(1)
                .width(10.0)
                .height(38.0)
                .background(argb(0x0100_0000))
                .vertical_alignment(VerticalAlignment::Center)
                .on_pointer_pressed(move |info| resize_cb.call(info))
                .content(
                    Border::new()
                        .width(1.0)
                        .height(18.0)
                        .background(argb(pal.stroke_strong))
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                );
            Border::new()
                .grid_column(idx as i32)
                .content(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Pixel(10.0)])
                        .children((
                            Button::new()
                                .grid_column(0)
                                .automation_name(lbl.clone())
                                .style(ButtonStyle::Subtle)
                                .height(42.0)
                                .min_height(0.0)
                                .padding(Thickness::new(4.0, 2.0, 2.0, 2.0))
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .horizontal_content_alignment(if right {
                                    HorizontalAlignment::Right
                                } else {
                                    HorizontalAlignment::Left
                                })
                                .content(btn_content)
                                .on_click(cx.message(Message::SortBy(col))),
                            resize_grip,
                        )),
                )
                .menu(header_menu)
        })
        .collect();

    let header_row = Border::new()
        .grid_row(0)
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(12.0, 2.0, 16.0, 2.0))
        .content(
            Grid::new()
                .columns(lengths.clone())
                .column_spacing(10.0)
                .children(header_cells),
        );

    // Virtualized full process list — zero `.take(80)` cap!
    let rows = state.rows.clone();
    let rows_for_keys = rows.clone();
    let selected = state.selected_keys.clone();
    let expanded = state.expanded.clone();
    let tree_expanded = state.tree_expanded.clone();
    let sections_folded = state.sections.clone();
    let view_mode = state.view_mode;
    let byte_unit = state.byte_unit;
    let defs_arc = Arc::new(defs.clone());
    let lengths_arc = Arc::new(lengths);
    let sender = cx.sender();
    let row_menu_cb = cx.callback(|(row_key, action): (String, String)| Message::RowMenuAction {
        row_key,
        action,
    });

    let source = VirtualSource::new(
        state.revision,
        rows.len(),
        move |index| {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            rows_for_keys[index].key.hash(&mut hasher);
            hasher.finish()
        },
        move |index| {
            let row = &rows[index];
            let row_key = row.key.clone();
            let is_section = row.section.is_some();
            let is_selected = selected.contains(&row_key);

            if is_section {
                let folded = sections_folded.contains(&row_key);
                let chevron = if folded { "▸" } else { "▾" };
                let s = sender.clone();
                let key_click = row_key.clone();
                return Button::new()
                    .automation_name(row.title.clone())
                    .style(ButtonStyle::Subtle)
                    .height(28.0)
                    .min_height(0.0)
                    .padding(Thickness::new(12.0, 0.0, 12.0, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Left)
                    .content(
                        TextBlock::new()
                            .text(format!("{chevron}  {}", row.title))
                            .font_family(SANS)
                            .font_size(12.0)
                            .foreground(argb(pal.accent)),
                    )
                    .on_click(move || {
                        let _ = s.send(Message::ToggleExpand(key_click.clone()));
                    })
                    .into();
            }

            let is_expandable = row.expandable;
            let is_open = if view_mode == ProcessView::Tree {
                tree_expanded.contains(&row_key)
            } else {
                expanded.contains(&row_key)
            };
            let indent = (row.depth as f64) * 16.0;
            let prefix = if is_expandable {
                if is_open { "▾ " } else { "▸ " }
            } else {
                ""
            };

            let cells: Vec<View> = defs_arc
                .iter()
                .enumerate()
                .map(|(col_idx, def)| {
                    if def.col == ProcessColumn::Name {
                        let primary = row.primary_process();
                        let exe_icon = primary
                            .and_then(|p| p.path.as_deref())
                            .and_then(|path| icon_cache.borrow().get_cached(path));
                        let icon_view: View = if let Some(img) = exe_icon {
                            Image::new()
                                .width(16.0)
                                .height(16.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .source_data(img)
                                .into()
                        } else {
                            Border::new()
                                .width(16.0)
                                .height(16.0)
                                .corner_radius(3.0)
                                .background(argb(pal.layer_strong))
                                .vertical_alignment(VerticalAlignment::Center)
                                .into()
                        };

                        let mut name_parts: Vec<View> = vec![icon_view];
                        if !prefix.is_empty() {
                            name_parts.push(
                                TextBlock::new()
                                    .text(prefix)
                                    .font_family(SANS)
                                    .font_size(11.0)
                                    .foreground(argb(pal.ink3))
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .into(),
                            );
                        }
                        name_parts.push(
                            TextBlock::new()
                                .text(row.title.clone())
                                .font_family(SANS)
                                .font_size(12.5)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(pal.ink))
                                .vertical_alignment(VerticalAlignment::Center)
                                .into(),
                        );

                        // Muted secondary `.exe` filename when friendly name differs
                        if let Some(p) = primary
                            && !p.name.eq_ignore_ascii_case(&row.title)
                        {
                            name_parts.push(
                                TextBlock::new()
                                    .text(p.name.as_ref())
                                    .font_family(SANS)
                                    .font_size(11.0)
                                    .text_trimming(TextTrimming::CharacterEllipsis)
                                    .foreground(argb(pal.ink3))
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .into(),
                            );
                        }

                        // Rounded pill badge for process group counts (`3`)
                        if matches!(row.kind, RowKind::ProcessGroup { .. }) && row.member_count() > 1
                        {
                            name_parts.push(
                                Border::new()
                                    .background(argb(pal.layer_strong))
                                    .border_brush(argb(pal.stroke))
                                    .border_thickness(1.0)
                                    .corner_radius(8.0)
                                    .padding(Thickness::new(5.0, 0.0, 5.0, 0.0))
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .content(
                                        TextBlock::new()
                                            .text(row.member_count().to_string())
                                            .font_family(MONO)
                                            .font_size(10.0)
                                            .foreground(argb(pal.ink2)),
                                    )
                                    .into(),
                            );
                        }

                        return Border::new()
                            .grid_column(col_idx as i32)
                            .padding(Thickness::new(indent, 2.0, 4.0, 2.0))
                            .content(
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(6.0)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .children(name_parts),
                            )
                            .into();
                    }

                    let right = is_right_aligned(def.format);
                    let display = format_cell(row, def.col, byte_unit);
                    let heat_bg = cell_heat(row, def.col, pal);
                    let fg = if def.col == ProcessColumn::Cpu
                        && row.metric(ProcessColumn::Cpu).unwrap_or(0.0) >= 10.0
                    {
                        pal.cpu
                    } else if def.col == ProcessColumn::Mem
                        && row.metric(ProcessColumn::Mem).unwrap_or(0.0) >= 512.0 * 1024.0 * 1024.0
                    {
                        pal.mem
                    } else {
                        pal.ink2
                    };

                    let mut tb = TextBlock::new()
                        .text(display)
                        .font_family(if right { MONO } else { SANS })
                        .font_size(if right { 11.5 } else { 12.5 })
                        .text_trimming(TextTrimming::CharacterEllipsis)
                        .foreground(argb(fg))
                        .vertical_alignment(VerticalAlignment::Center);
                    if right {
                        tb = tb.horizontal_alignment(HorizontalAlignment::Right);
                    }

                    let mut cell = Border::new()
                        .grid_column(col_idx as i32)
                        .corner_radius(3.0)
                        .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                        .content(tb);
                    if heat_bg != 0 {
                        cell = cell.background(argb(heat_bg));
                    }
                    cell.into()
                })
                .collect();

            let row_grid = Grid::new()
                .columns((*lengths_arc).clone())
                .column_spacing(10.0)
                .children(cells);

            let row_bg = if is_selected {
                pal.control_checked
            } else if index % 2 == 1 {
                pal.layer
            } else {
                0x0000_0000
            };

            let row_menu = build_row_context_menu(row, &row_key, row_menu_cb.clone());
            let s_click = sender.clone();
            let key_click = row_key.clone();
            let uia_name = if let Some(pid) = row.pid() {
                format!("{} (PID {pid})", row.title)
            } else {
                row.title.clone()
            };

            let s_ptr = sender.clone();
            let key_ptr = row_key.clone();
            Border::new()
                .background(argb(row_bg))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(12.0, 1.0, 16.0, 1.0))
                .on_pointer_pressed(RoutedCallback::new(move |ev: PointerEventInfo| {
                    if ev.is_left_button_pressed {
                        let ctrl = ev.modifiers.contains(InputModifiers::CONTROL);
                        let shift = ev.modifiers.contains(InputModifiers::SHIFT);
                        if ctrl || shift {
                            let _ = s_ptr.send(Message::SelectRow {
                                key: key_ptr.clone(),
                                ctrl,
                                shift,
                            });
                            return true;
                        }
                    }
                    false
                }))
                .content(
                    Button::new()
                        .automation_name(uia_name)
                        .style(ButtonStyle::Subtle)
                        .height(28.0)
                        .min_height(0.0)
                        .padding(0.0)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Stretch)
                        .content(row_grid)
                        .on_click(move || {
                            if is_expandable && is_selected {
                                let _ = s_click.send(Message::ToggleExpand(key_click.clone()));
                            } else {
                                let _ = s_click.send(Message::SelectRow {
                                    key: key_click.clone(),
                                    ctrl: false,
                                    shift: false,
                                });
                            }
                        }),
                )
                .menu(row_menu)
        },
    );

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            header_row,
            ScrollViewer::new()
                .grid_row(1)
                .content(ItemsRepeater::new().virtual_source(source)),
        ))
        .into()
}

fn cell_heat(row: &Row, col: ProcessColumn, pal: Palette) -> u32 {
    match col {
        ProcessColumn::Cpu => {
            let v = row.metric(col).unwrap_or(0.0);
            if v >= 25.0 {
                (pal.danger & 0x00FF_FFFF) | 0x3800_0000
            } else if v >= 8.0 {
                (pal.io & 0x00FF_FFFF) | 0x2800_0000
            } else if v >= 1.5 {
                (pal.cpu & 0x00FF_FFFF) | 0x1800_0000
            } else {
                0
            }
        }
        ProcessColumn::Mem | ProcessColumn::WorkingSet | ProcessColumn::Commit => {
            let v = row.metric(col).unwrap_or(0.0);
            if v >= 1024.0 * 1024.0 * 1024.0 {
                (pal.mem & 0x00FF_FFFF) | 0x2C00_0000
            } else if v >= 256.0 * 1024.0 * 1024.0 {
                (pal.mem & 0x00FF_FFFF) | 0x1800_0000
            } else {
                0
            }
        }
        ProcessColumn::Gpu => {
            let v = row.metric(col).unwrap_or(0.0);
            if v >= 15.0 {
                (pal.gpu & 0x00FF_FFFF) | 0x2C00_0000
            } else if v >= 3.0 {
                (pal.gpu & 0x00FF_FFFF) | 0x1800_0000
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn build_row_context_menu(
    row: &Row,
    row_key: &str,
    on_action: Callback<(String, String)>,
) -> Menu {
    let key_owned = row_key.to_owned();
    let is_explorer = row
        .primary_process()
        .is_some_and(|p| p.name.eq_ignore_ascii_case("explorer.exe"));
    let suspended = row.primary_process().is_some_and(|p| p.suspended);
    let efficiency = row
        .primary_process()
        .and_then(|p| ProcessColumn::Efficiency.process_metric(p))
        .is_some_and(|v| v >= 0.5);
    let has_path = row
        .primary_process()
        .and_then(|p| p.path.as_deref())
        .is_some();

    let mut items = vec![
        MenuItem::item("end", i18n::t("common.endProcess")),
        MenuItem::item("end-tree", i18n::t("common.endProcessTree")),
    ];
    if is_explorer {
        items.push(MenuItem::item(
            "restart-explorer",
            i18n::t("tasks.explorer.title"),
        ));
    }
    items.push(MenuItem::separator("sep-1"));
    items.push(MenuItem::item(
        if suspended { "resume" } else { "suspend" },
        if suspended {
            i18n::t("processes.menu.resume")
        } else {
            i18n::t("processes.menu.suspend")
        },
    ));
    items.push(MenuItem::item(
        if efficiency {
            "efficiency-off"
        } else {
            "efficiency-on"
        },
        i18n::t("common.efficiencyMode"),
    ));
    items.push(MenuItem::item("priority-dialog", i18n::t("details.priority")));
    items.push(MenuItem::separator("sep-2"));
    items.push(MenuItem::item("inspector", i18n::t("details.inspector.title")));
    items.push(MenuItem::item("dump", i18n::t("processes.menu.createDump")));
    items.push(MenuItem::item("debug", i18n::t("processes.menu.debug")));
    items.push(MenuItem::submenu(
        "window-sub",
        i18n::t("processes.window.label"),
        [
            MenuItem::item("win-switch", i18n::t("processes.window.restore")),
            MenuItem::item("win-front", i18n::t("processes.window.bringToFront")),
            MenuItem::item("win-min", i18n::t("processes.window.minimize")),
            MenuItem::item("win-max", i18n::t("processes.window.maximize")),
            MenuItem::item("win-close", i18n::t("processes.window.close")),
        ],
    ));
    items.push(MenuItem::separator("sep-3"));
    items.push(MenuItem::item("toggle-featured", i18n::t("processes.featured.title")));
    items.push(MenuItem::item("edit-note", i18n::t("common.marks.editNote")));
    if has_path {
        items.push(MenuItem::item("reveal", i18n::t("common.openFileLocation")));
    }
    items.push(MenuItem::submenu(
        "copy-sub",
        i18n::t("common.edit.copy"),
        [
            MenuItem::item("copy-name", i18n::t("common.copyName")),
            MenuItem::item("copy-path", i18n::t("common.copyPath")),
            MenuItem::item("copy-pid", i18n::t("processes.column.pid.label")),
            MenuItem::item("copy-cmdline", i18n::t("details.section.commandLine")),
        ],
    ));

    Menu::new(items, move |action: Key| {
        on_action.call((key_owned.clone(), action.as_str().unwrap_or("").to_owned()));
    })
}

fn build_details_pane<C: Component<Message = Message>>(
    state: &ProcessesState,
    snap: &Arc<Snapshot>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let header = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto, GridLength::Auto])
        .column_spacing(4.0)
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(i18n::t("shell.details.label"))
                .font_family(SANS)
                .font_size(13.0)
                .foreground(argb(pal.ink))
                .vertical_alignment(VerticalAlignment::Center),
            Button::new()
                .grid_column(1)
                .automation_name(i18n::t("details.resize"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .content("−")
                .on_click(cx.message(Message::AdjustDetailsWidth(-40.0))),
            Button::new()
                .grid_column(2)
                .automation_name(i18n::t("details.resize"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .content("+")
                .on_click(cx.message(Message::AdjustDetailsWidth(40.0))),
            Button::new()
                .grid_column(3)
                .automation_name(i18n::t("common.close"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .content("✕")
                .on_click(cx.message(Message::ToggleDetails)),
        ));

    let content: View = if let Some(row) = state.focused_row()
        && let Some(p) = row.primary_process()
    {
        let mut pairs: Vec<(String, String)> = vec![
            (i18n::t("processes.column.name.label"), p.name.to_string()),
            (i18n::t("processes.column.pid.label"), p.pid.to_string()),
            (i18n::t("details.parent"), p.ppid.to_string()),
            (
                i18n::t("processes.column.cpu.label"),
                format!("{:.1}%", p.cpu),
            ),
            (
                i18n::t("details.privateWs"),
                state.byte_unit.memory(p.private_ws as f64),
            ),
            (
                i18n::t("details.workingSet"),
                state.byte_unit.memory(p.working_set as f64),
            ),
            (
                i18n::t("details.commit"),
                state.byte_unit.memory(p.commit as f64),
            ),
            (
                i18n::t("processes.column.threads.label"),
                p.threads.to_string(),
            ),
            (
                i18n::t("processes.column.handles.label"),
                p.handles.to_string(),
            ),
            (
                i18n::t("details.session"),
                p.session_id.to_string(),
            ),
        ];
        if let Some(ref path) = p.path {
            pairs.push((i18n::t("details.section.location"), path.to_string()));
        }
        if let Some(ref cmd) = p.facts.command_line {
            pairs.push((i18n::t("details.section.commandLine"), cmd.to_string()));
        }
        if let Some(note) = state.notes.get(p.name.as_ref()) {
            pairs.push((i18n::t("common.marks.note"), note.clone()));
        }

        let kv_views: Vec<View> = pairs
            .into_iter()
            .map(|(k, v)| {
                StackPanel::new()
                    .spacing(2.0)
                    .children((
                        TextBlock::new()
                            .text(k)
                            .font_family(SANS)
                            .font_size(11.0)
                            .foreground(argb(pal.ink3)),
                        TextBlock::new()
                            .text(v)
                            .font_family(MONO)
                            .font_size(11.5)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .foreground(argb(pal.ink)),
                    ))
                    .into()
            })
            .collect();

        let actions_bar = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .automation_name(i18n::t("common.endProcess"))
                    .style(ButtonStyle::Accent)
                    .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                    .content(i18n::t("common.endProcess"))
                    .on_click(cx.message(Message::OpenEndSelected { direct: false })),
                Button::new()
                    .automation_name(i18n::t("details.inspector.title"))
                    .style(ButtonStyle::Subtle)
                    .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                    .content(i18n::t("details.inspector.title"))
                    .on_click(cx.message(Message::OpenInspectorForSelected)),
            ));

        ScrollViewer::new()
            .content(
                StackPanel::new()
                    .spacing(10.0)
                    .children((actions_bar, StackPanel::new().spacing(8.0).children(kv_views))),
            )
            .into()
    } else {
        let hw = &snap.hardware;
        let gpu_name = hw
            .gpus
            .first()
            .map(|g| g.info.name.clone())
            .unwrap_or_else(|| "—".into());
        let disk_summary = hw
            .disks
            .first()
            .map(|d| format!("{} ({})", d.info.model, state.byte_unit.capacity(d.info.size as f64)))
            .unwrap_or_else(|| "—".into());
        let overview_pairs = vec![
            (i18n::t("details.overview.cpu"), hw.cpu.name.clone()),
            (
                i18n::t("common.resource.memory"),
                state.byte_unit.memory(snap.system.mem_total as f64),
            ),
            (i18n::t("details.overview.disk"), disk_summary),
            (i18n::t("details.overview.gpu"), gpu_name),
        ];
        let spec_views: Vec<View> = overview_pairs
            .into_iter()
            .map(|(k, v)| {
                StackPanel::new()
                    .spacing(2.0)
                    .children((
                        TextBlock::new()
                            .text(k)
                            .font_family(SANS)
                            .font_size(11.0)
                            .foreground(argb(pal.ink3)),
                        TextBlock::new()
                            .text(v)
                            .font_family(SANS)
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap)
                            .foreground(argb(pal.ink)),
                    ))
                    .into()
            })
            .collect();
        ScrollViewer::new()
            .content(
                StackPanel::new().spacing(10.0).children((
                    TextBlock::new()
                        .text(i18n::t("details.overview.title"))
                        .font_family(SANS)
                        .font_size(15.0)
                        .foreground(argb(pal.ink)),
                    StackPanel::new().spacing(8.0).children(spec_views),
                    TextBlock::new()
                        .text(i18n::t("details.overview.selectTip"))
                        .font_family(SANS)
                        .font_size(12.0)
                        .text_wrapping(TextWrapping::Wrap)
                        .foreground(argb(pal.ink3)),
                )),
            )
            .into()
    };

    Border::new()
        .background(argb(pal.layer))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(1.0, 0.0, 0.0, 0.0))
        .padding(Thickness::new(14.0, 10.0, 14.0, 10.0))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .row_spacing(10.0)
                .children((
                    Border::new().grid_row(0).content(header),
                    Border::new().grid_row(1).content(content),
                )),
        )
        .into()
}
