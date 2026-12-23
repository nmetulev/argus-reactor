//! Complete Components configuration page (5 searchable sections: `tray`, `desktop`, `taskbar`,
//! `thresholds`, `planned`) with live preview and real native component toggles.

use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use windows_reactor::*;

use crate::i18n;
use crate::icons::glyph;
use crate::message::Message;
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComponentSection {
    #[default]
    Tray,
    Desktop,
    Taskbar,
    Thresholds,
    Planned,
}

impl ComponentSection {
    pub const ALL: [Self; 5] = [
        Self::Tray,
        Self::Desktop,
        Self::Taskbar,
        Self::Thresholds,
        Self::Planned,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Tray => "tray",
            Self::Desktop => "desktop",
            Self::Taskbar => "taskbar",
            Self::Thresholds => "thresholds",
            Self::Planned => "planned",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Tray => glyph::APPS,
            Self::Desktop => glyph::DESKTOP,
            Self::Taskbar => glyph::TASKBAR,
            Self::Thresholds => glyph::GAUGE,
            Self::Planned => glyph::STAR,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeskStyle {
    #[default]
    List,
    Curves,
    Gauges,
    Strip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskbarStyle {
    #[default]
    Labels,
    Graphs,
    Curves,
    Capsules,
    Figures,
}

#[derive(Clone, Debug)]
pub struct ComponentsState {
    pub section: ComponentSection,
    pub search: String,
    pub tray_enabled: bool,
    pub tray_icon_style: usize,
    pub tray_hover_card: bool,
    pub tray_right_click_panel: bool,
    pub tray_reopen_default: bool,
    pub tray_refresh_index: usize,
    pub quick_panel_open: bool,

    pub desktop_enabled: bool,
    pub desktop_style: DeskStyle,
    pub desktop_topmost: bool,
    pub desktop_locked: bool,
    pub desktop_click_through: bool,
    pub desktop_opacity: u8,

    pub taskbar_enabled: bool,
    pub taskbar_style: TaskbarStyle,
    pub taskbar_offset_px: i32,
    #[allow(dead_code)]
    pub taskbar_swapped: bool,

    pub high_threshold: u8,
    pub critical_threshold: u8,
}

impl Default for ComponentsState {
    fn default() -> Self {
        Self {
            section: ComponentSection::Tray,
            search: String::new(),
            tray_enabled: false,
            tray_icon_style: 1,
            tray_hover_card: true,
            tray_right_click_panel: true,
            tray_reopen_default: false,
            tray_refresh_index: 2,
            quick_panel_open: false,
            desktop_enabled: false,
            desktop_style: DeskStyle::List,
            desktop_topmost: true,
            desktop_locked: false,
            desktop_click_through: false,
            desktop_opacity: 92,
            taskbar_enabled: false,
            taskbar_style: TaskbarStyle::Labels,
            taskbar_offset_px: 0,
            taskbar_swapped: false,
            high_threshold: 80,
            critical_threshold: 95,
        }
    }
}

pub fn build_components_page<C: Component<Message = Message>>(
    state: &ComponentsState,
    close_to_tray: bool,
    snapshot: Option<&Arc<Snapshot>>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let q = state.search.trim().to_ascii_lowercase();
    let rail_items: Vec<View> = ComponentSection::ALL
        .into_iter()
        .filter_map(|sec| {
            let lbl = i18n::t(&format!("components.sections.{}", sec.key()));
            if !q.is_empty() && !lbl.to_ascii_lowercase().contains(&q) {
                return None;
            }
            let active = state.section == sec;
            Some(
                Button::new()
                    .automation_name(lbl.clone())
                    .style(if active {
                        ButtonStyle::Accent
                    } else {
                        ButtonStyle::Subtle
                    })
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Left)
                    .padding(Thickness::new(10.0, 7.0, 10.0, 7.0))
                    .content(
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(10.0)
                            .children((
                                FontIcon::new()
                                    .glyph(sec.icon())
                                    .font_size(14.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                                TextBlock::new()
                                    .text(lbl)
                                    .font_family(SANS)
                                    .font_size(13.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                            )),
                    )
                    .on_click(cx.message(Message::SelectComponentSection(sec)))
                    .into(),
            )
        })
        .collect();

    let rail = Border::new()
        .grid_column(0)
        .background(argb(pal.layer))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 1.0, 0.0))
        .padding(Thickness::new(10.0, 10.0, 10.0, 10.0))
        .content(
            StackPanel::new().spacing(8.0).children((
                TextBox::new()
                    .automation_name(i18n::t("shell.search.short"))
                    .placeholder_text(i18n::t("shell.search.short"))
                    .text(state.search.clone())
                    .on_text_changed(cx.callback(|s: Rc<str>| {
                        Message::ComponentsSearchChanged(s.to_string())
                    })),
                StackPanel::new().spacing(3.0).children(rail_items),
            )),
        );

    let body = build_section(state, close_to_tray, snapshot, pal, cx);
    Grid::new()
        .columns([GridLength::Pixel(236.0), GridLength::STAR])
        .children((
            rail,
            ScrollViewer::new().grid_column(1).content(
                Border::new()
                    .padding(Thickness::new(26.0, 20.0, 26.0, 24.0))
                    .content(body),
            ),
        ))
        .into()
}

fn build_section<C: Component<Message = Message>>(
    state: &ComponentsState,
    close_to_tray: bool,
    snapshot: Option<&Arc<Snapshot>>,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let title = i18n::t(&format!("components.sections.{}", state.section.key()));
    let live_summary = snapshot
        .map(|s| {
            let mem_pct = if s.system.mem_total > 0 {
                (s.system.mem_used as f64 / s.system.mem_total as f64) * 100.0
            } else {
                0.0
            };
            format!(
                "{} {:.0}%  ·  {} {:.0}%",
                i18n::t("common.resource.cpu"),
                s.system.cpu,
                i18n::t("common.resource.memory"),
                mem_pct
            )
        })
        .unwrap_or_else(|| i18n::t("shell.loadingProcesses"));

    let mut children: Vec<View> = vec![
        TextBlock::new()
            .text(title)
            .font_family(SANS)
            .font_size(20.0)
            .foreground(argb(pal.ink))
            .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
            .into(),
    ];

    match state.section {
        ComponentSection::Tray => {
            let icon_styles = vec![
                i18n::t("components.tray.icon.logo"),
                i18n::t("components.tray.icon.load"),
                i18n::t("components.tray.icon.share"),
                i18n::t("components.tray.icon.number"),
                i18n::t("components.tray.icon.runner"),
            ];
            let tray_intervals = vec!["1 s".to_owned(), "2 s".to_owned(), "5 s".to_owned(), "10 s".to_owned()];

            children.push(fluent_card(
                glyph::APPS,
                &i18n::t("components.tray.show.title"),
                &i18n::t("components.tray.show.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("components.tray.show.title"))
                    .is_on(state.tray_enabled)
                    .on_toggled(cx.callback(|_: bool| Message::ToggleTrayIcon))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::PERFORMANCE,
                &i18n::t("components.tray.icon.title"),
                &i18n::t("components.tray.icon.desc"),
                ComboBox::new()
                    .automation_name(i18n::t("components.tray.icon.title"))
                    .items_source(icon_styles)
                    .selected_index(Some(state.tray_icon_style))
                    .on_selection_changed(cx.callback(Message::SetTrayIconStyle))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::PANEL_RIGHT,
                &i18n::t("components.tray.card.title"),
                &i18n::t("components.tray.card.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("components.tray.card.title"))
                    .is_on(state.tray_hover_card)
                    .on_toggled(cx.callback(|_: bool| Message::ToggleTrayHoverCard))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::MORE,
                &i18n::t("components.tray.menu.title"),
                &i18n::t("components.tray.menu.desc"),
                segmented_pair(
                    &i18n::t("components.tray.menu.panel"),
                    &i18n::t("components.tray.menu.menu"),
                    state.tray_right_click_panel,
                    cx.message(Message::SetTrayRightClickPanel(true)),
                    cx.message(Message::SetTrayRightClickPanel(false)),
                    pal,
                ),
                pal,
            ));
            children.push(fluent_card(
                glyph::PIN,
                &i18n::t("settings.startup.closeToTray.title"),
                &i18n::t("settings.startup.closeToTray.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.startup.closeToTray.title"))
                    .is_on(close_to_tray)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("close_to_tray".into())
                    }))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::NAV_TOP,
                &i18n::t("settings.startup.trayPage.title"),
                &i18n::t("settings.startup.trayPage.desc"),
                segmented_pair(
                    &i18n::t("settings.startup.trayPage.current"),
                    &i18n::t("settings.startup.trayPage.default"),
                    !state.tray_reopen_default,
                    cx.message(Message::ToggleSettingBool("tray_reopen_current".into())),
                    cx.message(Message::ToggleSettingBool("tray_reopen_default".into())),
                    pal,
                ),
                pal,
            ));
            children.push(fluent_card(
                glyph::REFRESH,
                &i18n::t("settings.data.tray.title"),
                &i18n::t("settings.data.tray.desc"),
                ComboBox::new()
                    .automation_name(i18n::t("settings.data.tray.title"))
                    .items_source(tray_intervals)
                    .selected_index(Some(state.tray_refresh_index))
                    .on_selection_changed(cx.callback(Message::SetTrayRefreshIndex))
                    .into(),
                pal,
            ));
        }
        ComponentSection::Desktop => {
            children.push(fluent_card(
                glyph::DESKTOP,
                &i18n::t("components.desktop.title"),
                &i18n::t("components.desktop.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("components.desktop.title"))
                    .is_on(state.desktop_enabled)
                    .on_toggled(cx.callback(|_: bool| Message::ToggleDesktopMonitor))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::TREEMAP,
                &i18n::t("components.desktop.style.title"),
                &live_summary,
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((
                        style_btn(
                            &i18n::t("components.desktop.style.list"),
                            state.desktop_style == DeskStyle::List,
                            cx.message(Message::SetDeskStyle(DeskStyle::List)),
                        ),
                        style_btn(
                            &i18n::t("components.desktop.style.curves"),
                            state.desktop_style == DeskStyle::Curves,
                            cx.message(Message::SetDeskStyle(DeskStyle::Curves)),
                        ),
                        style_btn(
                            &i18n::t("components.desktop.style.gauges"),
                            state.desktop_style == DeskStyle::Gauges,
                            cx.message(Message::SetDeskStyle(DeskStyle::Gauges)),
                        ),
                    ))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::EYE,
                &i18n::t("components.desktop.title"),
                &format!("{}%", state.desktop_opacity),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .automation_name(format!("{} −", i18n::t("components.desktop.title")))
                            .style(ButtonStyle::Subtle)
                            .content("−")
                            .on_click(cx.message(Message::AdjustDeskOpacity(-10))),
                        TextBlock::new()
                            .text(format!("{}%", state.desktop_opacity))
                            .font_family(MONO)
                            .font_size(12.5)
                            .foreground(argb(pal.ink))
                            .vertical_alignment(VerticalAlignment::Center),
                        Button::new()
                            .automation_name(format!("{} +", i18n::t("components.desktop.title")))
                            .style(ButtonStyle::Subtle)
                            .content("+")
                            .on_click(cx.message(Message::AdjustDeskOpacity(10))),
                    ))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::PIN,
                &i18n::t("shell.window.onTop"),
                &i18n::t("components.desktop.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("shell.window.onTop"))
                    .is_on(state.desktop_topmost)
                    .on_toggled(cx.callback(|_: bool| Message::ToggleDeskFlag("topmost".into())))
                    .into(),
                pal,
            ));
            children.push(preview_strip(&live_summary, pal));
        }
        ComponentSection::Taskbar => {
            children.push(fluent_card(
                glyph::TASKBAR,
                &i18n::t("components.taskbar.title"),
                &i18n::t("components.taskbar.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("components.taskbar.title"))
                    .is_on(state.taskbar_enabled)
                    .on_toggled(cx.callback(|_: bool| Message::ToggleTaskbarMonitor))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::PERFORMANCE,
                &i18n::t("components.taskbar.style.title"),
                &live_summary,
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((
                        style_btn(
                            &i18n::t("components.taskbar.style.labels"),
                            state.taskbar_style == TaskbarStyle::Labels,
                            cx.message(Message::SetTaskbarStyle(TaskbarStyle::Labels)),
                        ),
                        style_btn(
                            &i18n::t("components.taskbar.style.graphs"),
                            state.taskbar_style == TaskbarStyle::Graphs,
                            cx.message(Message::SetTaskbarStyle(TaskbarStyle::Graphs)),
                        ),
                        style_btn(
                            &i18n::t("components.taskbar.style.curves"),
                            state.taskbar_style == TaskbarStyle::Curves,
                            cx.message(Message::SetTaskbarStyle(TaskbarStyle::Curves)),
                        ),
                        style_btn(
                            &i18n::t("components.taskbar.style.capsules"),
                            state.taskbar_style == TaskbarStyle::Capsules,
                            cx.message(Message::SetTaskbarStyle(TaskbarStyle::Capsules)),
                        ),
                        style_btn(
                            &i18n::t("components.taskbar.style.figures"),
                            state.taskbar_style == TaskbarStyle::Figures,
                            cx.message(Message::SetTaskbarStyle(TaskbarStyle::Figures)),
                        ),
                    ))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::SCALE,
                &i18n::t("components.taskbar.title"),
                &format!("{} px", state.taskbar_offset_px),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .automation_name(format!("{} −", i18n::t("components.taskbar.title")))
                            .style(ButtonStyle::Subtle)
                            .content("−")
                            .on_click(cx.message(Message::AdjustTaskbarOffset(-8))),
                        TextBlock::new()
                            .text(format!("{} px", state.taskbar_offset_px))
                            .font_family(MONO)
                            .font_size(12.5)
                            .foreground(argb(pal.ink))
                            .vertical_alignment(VerticalAlignment::Center),
                        Button::new()
                            .automation_name(format!("{} +", i18n::t("components.taskbar.title")))
                            .style(ButtonStyle::Subtle)
                            .content("+")
                            .on_click(cx.message(Message::AdjustTaskbarOffset(8))),
                    ))
                    .into(),
                pal,
            ));
            children.push(preview_strip(&live_summary, pal));
        }
        ComponentSection::Thresholds => {
            children.push(fluent_card(
                glyph::GAUGE,
                &i18n::t("components.thresholds.high"),
                &i18n::t("components.thresholds.desc"),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .automation_name(format!("{} −", i18n::t("components.thresholds.high")))
                            .style(ButtonStyle::Subtle)
                            .content("−")
                            .on_click(cx.message(Message::AdjustThreshold {
                                critical: false,
                                delta: -5,
                            })),
                        TextBlock::new()
                            .text(format!("{}%", state.high_threshold))
                            .font_family(MONO)
                            .font_size(12.5)
                            .foreground(argb(pal.io))
                            .vertical_alignment(VerticalAlignment::Center),
                        Button::new()
                            .automation_name(format!("{} +", i18n::t("components.thresholds.high")))
                            .style(ButtonStyle::Subtle)
                            .content("+")
                            .on_click(cx.message(Message::AdjustThreshold {
                                critical: false,
                                delta: 5,
                            })),
                    ))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::WARNING,
                &i18n::t("components.thresholds.critical"),
                &i18n::t("components.thresholds.desc"),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .automation_name(format!(
                                "{} −",
                                i18n::t("components.thresholds.critical")
                            ))
                            .style(ButtonStyle::Subtle)
                            .content("−")
                            .on_click(cx.message(Message::AdjustThreshold {
                                critical: true,
                                delta: -5,
                            })),
                        TextBlock::new()
                            .text(format!("{}%", state.critical_threshold))
                            .font_family(MONO)
                            .font_size(12.5)
                            .foreground(argb(0xFFFF6B6B))
                            .vertical_alignment(VerticalAlignment::Center),
                        Button::new()
                            .automation_name(format!(
                                "{} +",
                                i18n::t("components.thresholds.critical")
                            ))
                            .style(ButtonStyle::Subtle)
                            .content("+")
                            .on_click(cx.message(Message::AdjustThreshold {
                                critical: true,
                                delta: 5,
                            })),
                    ))
                    .into(),
                pal,
            ));
            children.push(fluent_card(
                glyph::REFRESH,
                &i18n::t("components.thresholds.resetAll"),
                &i18n::t("components.thresholds.desc"),
                Button::new()
                    .automation_name(i18n::t("components.thresholds.resetAll"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("components.thresholds.resetAll"))
                    .on_click(cx.message(Message::ResetThresholds))
                    .into(),
                pal,
            ));
        }
        ComponentSection::Planned => {
            children.push(fluent_card(
                glyph::STAR,
                &i18n::t("components.sections.planned"),
                &i18n::t("components.planned.state"),
                TextBlock::new()
                    .text(i18n::t("components.planned.state"))
                    .font_family(MONO)
                    .font_size(12.0)
                    .foreground(argb(pal.accent))
                    .into(),
                pal,
            ));
        }
    }

    StackPanel::new().spacing(8.0).children(children).into()
}

fn style_btn(label: &str, active: bool, on_click: Callback<()>) -> View {
    Button::new()
        .automation_name(label)
        .style(if active {
            ButtonStyle::Accent
        } else {
            ButtonStyle::Subtle
        })
        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
        .content(label)
        .on_click(on_click)
        .into()
}

fn segmented_pair(
    left_label: &str,
    right_label: &str,
    left_active: bool,
    on_left: Callback<()>,
    on_right: Callback<()>,
    pal: Palette,
) -> View {
    Border::new()
        .background(argb(pal.control))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(6.0)
        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(2.0)
                .children((
                    style_btn(left_label, left_active, on_left),
                    style_btn(right_label, !left_active, on_right),
                )),
        )
        .into()
}

fn fluent_card(icon: &str, title: &str, desc: &str, control: View, pal: Palette) -> View {
    Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(8.0)
        .padding(Thickness::new(16.0, 12.0, 16.0, 12.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .column_spacing(14.0)
                .children((
                    FontIcon::new()
                        .grid_column(0)
                        .glyph(icon)
                        .font_size(16.0)
                        .foreground(argb(pal.ink2))
                        .vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .grid_column(1)
                        .spacing(2.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            TextBlock::new()
                                .text(title)
                                .font_family(SANS)
                                .font_size(13.5)
                                .foreground(argb(pal.ink)),
                            TextBlock::new()
                                .text(desc)
                                .font_family(SANS)
                                .font_size(11.5)
                                .text_wrapping(TextWrapping::Wrap)
                                .foreground(argb(pal.ink3)),
                        )),
                    Border::new()
                        .grid_column(2)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(control),
                )),
        )
        .into()
}

fn preview_strip(live_summary: &str, pal: Palette) -> View {
    Border::new()
        .background(argb(pal.flyout))
        .border_brush(argb(pal.stroke_strong))
        .border_thickness(1.0)
        .corner_radius(8.0)
        .padding(Thickness::new(16.0, 10.0, 16.0, 10.0))
        .content(
            TextBlock::new()
                .text(live_summary)
                .font_family(MONO)
                .font_size(12.5)
                .foreground(argb(pal.accent)),
        )
        .into()
}
