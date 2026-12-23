//! Complete virtualized Services, Startup, and Network/Connections pages powered directly by
//! `argus_core::{services, startup, connections}` with filters, sorting, real actions, and
//! native right-click context menus.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_core::connections::Connection;
use argus_core::services::ServiceInfo;
use argus_core::startup::StartupItem;
use argus_view_logic::views::ConnectionView;
use windows_reactor::*;

use crate::i18n;
use crate::icons::glyph;
use crate::message::{Message, ResizeTable};
use crate::process_icons;
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServiceFilter {
    #[default]
    All,
    Running,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServiceSortCol {
    #[default]
    DisplayName,
    Name,
    Status,
    StartType,
    Pid,
    Description,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartupFilter {
    #[default]
    All,
    Registry,
    Folder,
    Package,
    Task,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnFilter {
    #[default]
    All,
    Listen,
    Established,
    Udp,
}

pub struct ListsState {
    pub services: Rc<Vec<ServiceInfo>>,
    pub services_loaded: bool,
    pub service_filter: ServiceFilter,
    pub selected_service: Option<String>,
    pub service_sort_col: ServiceSortCol,
    pub service_sort_desc: bool,
    pub service_col_widths: [f64; 6],
    pub services_rev: u64,

    pub startup: Rc<Vec<StartupItem>>,
    pub startup_loaded: bool,
    pub startup_filter: StartupFilter,
    pub startup_col_widths: [f64; 6],
    pub startup_rev: u64,

    pub connections: Rc<Vec<Connection>>,
    pub connections_loaded: bool,
    pub conn_view: ConnectionView,
    pub conn_filter: ConnFilter,
    pub conn_hide_system: bool,
    pub conn_col_widths: [f64; 8],
    pub connections_rev: u64,
}

impl Default for ListsState {
    fn default() -> Self {
        Self {
            services: Rc::new(Vec::new()),
            services_loaded: false,
            service_filter: ServiceFilter::All,
            selected_service: None,
            service_sort_col: ServiceSortCol::DisplayName,
            service_sort_desc: false,
            service_col_widths: [220.0, 145.0, 112.0, 145.0, 72.0, 340.0],
            services_rev: 1,
            startup: Rc::new(Vec::new()),
            startup_loaded: false,
            startup_filter: StartupFilter::All,
            startup_col_widths: [230.0, 155.0, 120.0, 108.0, 175.0, 320.0],
            startup_rev: 1,
            connections: Rc::new(Vec::new()),
            connections_loaded: false,
            conn_view: ConnectionView::List,
            conn_filter: ConnFilter::All,
            conn_hide_system: false,
            conn_col_widths: [195.0, 68.0, 88.0, 165.0, 76.0, 165.0, 76.0, 118.0],
            connections_rev: 1,
        }
    }
}

pub fn build_services_page<C: Component<Message = Message>>(
    state: &ListsState,
    query: &str,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let sel_svc = state
        .selected_service
        .as_deref()
        .and_then(|name| state.services.iter().find(|s| s.name == name));
    let can_start = sel_svc.is_some_and(|s| s.state != "running");
    let can_stop = sel_svc.is_some_and(|s| s.state == "running");
    let sel_name_start = sel_svc.map(|s| s.name.clone()).unwrap_or_default();
    let sel_name_stop = sel_name_start.clone();
    let sel_name_restart = sel_name_start.clone();

    let filter_bar = Border::new()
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
                        .spacing(6.0)
                        .children((
                            filter_btn(
                                &i18n::t("services.filter.all"),
                                state.service_filter == ServiceFilter::All,
                                cx.message(Message::SetServiceFilter(ServiceFilter::All)),
                            ),
                            filter_btn(
                                &i18n::t("services.filter.running"),
                                state.service_filter == ServiceFilter::Running,
                                cx.message(Message::SetServiceFilter(ServiceFilter::Running)),
                            ),
                            filter_btn(
                                &i18n::t("services.filter.stopped"),
                                state.service_filter == ServiceFilter::Stopped,
                                cx.message(Message::SetServiceFilter(ServiceFilter::Stopped)),
                            ),
                        )),
                    Border::new().grid_column(1),
                    StackPanel::new()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children((
                            Button::new()
                                .automation_name(i18n::t("services.control.start"))
                                .style(ButtonStyle::Subtle)
                                .is_enabled(can_start)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::PLAY).font_size(12.0))
                                .on_click(cx.message(Message::ServiceMenuAction {
                                    name: sel_name_start,
                                    action: "start".into(),
                                })),
                            Button::new()
                                .automation_name(i18n::t("services.control.stop"))
                                .style(ButtonStyle::Subtle)
                                .is_enabled(can_stop)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::STOP).font_size(12.0))
                                .on_click(cx.message(Message::ServiceMenuAction {
                                    name: sel_name_stop,
                                    action: "stop".into(),
                                })),
                            Button::new()
                                .automation_name(i18n::t("services.control.restart"))
                                .style(ButtonStyle::Subtle)
                                .is_enabled(can_stop)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::REFRESH).font_size(12.0))
                                .on_click(cx.message(Message::ServiceMenuAction {
                                    name: sel_name_restart,
                                    action: "restart".into(),
                                })),
                            Border::new()
                                .width(1.0)
                                .height(16.0)
                                .background(argb(pal.stroke))
                                .margin(Thickness::new(4.0, 0.0, 4.0, 0.0))
                                .vertical_alignment(VerticalAlignment::Center),
                            Button::new()
                                .automation_name(i18n::t("services.control.openConsoleTitle"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::EXTERNAL).font_size(12.0))
                                .on_click(cx.message(Message::OpenServicesConsole)),
                            Button::new()
                                .automation_name(i18n::t("shell.page.services"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::SYNC).font_size(12.0))
                                .on_click(cx.message(Message::RefreshServices)),
                        )),
                )),
        );

    if !state.services_loaded {
        return Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((filter_bar, centered_msg(&i18n::t("services.loading"), pal)))
            .into();
    }

    let running_count = state.services.iter().filter(|s| s.state == "running").count();
    let total_count = state.services.len();

    let q = query.trim().to_ascii_lowercase();
    let mut filtered_vec: Vec<ServiceInfo> = state
        .services
        .iter()
        .filter(|s| match state.service_filter {
            ServiceFilter::All => true,
            ServiceFilter::Running => s.state == "running",
            ServiceFilter::Stopped => s.state == "stopped",
        })
        .filter(|s| {
            q.is_empty()
                || s.name.to_ascii_lowercase().contains(&q)
                || s.display_name.to_ascii_lowercase().contains(&q)
                || s.pid.to_string().contains(&q)
                || s.description
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&q))
        })
        .cloned()
        .collect();

    filtered_vec.sort_by(|a, b| {
        let ord = match state.service_sort_col {
            ServiceSortCol::DisplayName => a
                .display_name
                .to_ascii_lowercase()
                .cmp(&b.display_name.to_ascii_lowercase()),
            ServiceSortCol::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            ServiceSortCol::Status => a.state.cmp(b.state),
            ServiceSortCol::StartType => a.start_type.cmp(&b.start_type),
            ServiceSortCol::Pid => a.pid.cmp(&b.pid),
            ServiceSortCol::Description => a
                .description
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase()
                .cmp(&b.description.as_deref().unwrap_or("").to_ascii_lowercase()),
        };
        if state.service_sort_desc {
            ord.reverse()
        } else {
            ord
        }
    });
    let filtered = Rc::new(filtered_vec);

    let sw = state.service_col_widths;
    let cols = [
        GridLength::Pixel(sw[0]),
        GridLength::Pixel(sw[1]),
        GridLength::Pixel(sw[2]),
        GridLength::Pixel(sw[3]),
        GridLength::Pixel(sw[4]),
        GridLength::Pixel(sw[5]),
        GridLength::STAR,
    ];
    let header = Border::new()
        .grid_row(0)
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(14.0, 4.0, 16.0, 4.0))
        .content(
            Grid::new().columns(cols).column_spacing(10.0).children((
                resizable_head(
                    sort_col_head(
                        &i18n::t("services.column.display"),
                        0,
                        false,
                        state.service_sort_col == ServiceSortCol::DisplayName,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::DisplayName)),
                    ),
                    0,
                    ResizeTable::Services,
                    sw[0],
                    100.0,
                    500.0,
                    pal,
                    cx,
                ),
                resizable_head(
                    sort_col_head(
                        &i18n::t("common.name"),
                        0,
                        false,
                        state.service_sort_col == ServiceSortCol::Name,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::Name)),
                    ),
                    1,
                    ResizeTable::Services,
                    sw[1],
                    80.0,
                    360.0,
                    pal,
                    cx,
                ),
                resizable_head(
                    sort_col_head(
                        &i18n::t("common.status"),
                        0,
                        false,
                        state.service_sort_col == ServiceSortCol::Status,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::Status)),
                    ),
                    2,
                    ResizeTable::Services,
                    sw[2],
                    76.0,
                    220.0,
                    pal,
                    cx,
                ),
                resizable_head(
                    sort_col_head(
                        &i18n::t("services.column.startType"),
                        0,
                        false,
                        state.service_sort_col == ServiceSortCol::StartType,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::StartType)),
                    ),
                    3,
                    ResizeTable::Services,
                    sw[3],
                    90.0,
                    260.0,
                    pal,
                    cx,
                ),
                resizable_head(
                    sort_col_head(
                        &i18n::t("processes.column.pid.label"),
                        0,
                        true,
                        state.service_sort_col == ServiceSortCol::Pid,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::Pid)),
                    ),
                    4,
                    ResizeTable::Services,
                    sw[4],
                    56.0,
                    160.0,
                    pal,
                    cx,
                ),
                resizable_head(
                    sort_col_head(
                        &i18n::t("services.column.description"),
                        0,
                        false,
                        state.service_sort_col == ServiceSortCol::Description,
                        state.service_sort_desc,
                        pal,
                        cx.message(Message::SortServices(ServiceSortCol::Description)),
                    ),
                    5,
                    ResizeTable::Services,
                    sw[5],
                    140.0,
                    900.0,
                    pal,
                    cx,
                ),
            )),
        );

    let rows = filtered.clone();
    let keys = filtered.clone();
    let selected_svc = state.selected_service.clone();
    let select_cb = cx.callback(Message::SelectService);
    let menu_cb = cx.callback(|(name, action): (String, String)| Message::ServiceMenuAction {
        name,
        action,
    });

    let source = VirtualSource::new(
        state.services_rev,
        rows.len(),
        move |i| hash_str(&keys[i].name),
        move |i| {
            let s = &rows[i];
            let is_sel = selected_svc.as_deref() == Some(s.name.as_str());
            let bg = if is_sel {
                pal.control_checked
            } else if i % 2 == 1 {
                pal.layer
            } else {
                0
            };
            let state_key = format!("services.state.{}", s.state);
            let state_text = i18n::t(&state_key);
            let dot_color = match s.state {
                "running" => pal.net,
                "startPending" | "stopPending" | "pausePending" | "continuePending" => pal.io,
                _ => pal.ink3,
            };
            let start_text = s
                .start_type
                .map(|st| i18n::t(&format!("services.startType.{st}")))
                .unwrap_or_else(|| "—".into());
            let pid_text = if s.pid > 0 {
                s.pid.to_string()
            } else {
                "—".into()
            };
            let svc_name = s.name.clone();
            let svc_name_sel = s.name.clone();
            let cb = menu_cb.clone();
            let sel_cb = select_cb.clone();
            let menu = Menu::new(
                [
                    MenuItem::item("start", i18n::t("services.control.start")),
                    MenuItem::item("stop", i18n::t("services.control.stop")),
                    MenuItem::item("restart", i18n::t("services.control.restart")),
                    MenuItem::separator("s-sep1"),
                    MenuItem::submenu(
                        "start-type",
                        i18n::t("services.column.startType"),
                        [
                            MenuItem::item("st-auto", i18n::t("services.startType.auto")),
                            MenuItem::item("st-delayed", i18n::t("services.startType.autoDelayed")),
                            MenuItem::item("st-manual", i18n::t("services.startType.manual")),
                            MenuItem::item("st-disabled", i18n::t("services.startType.disabled")),
                        ],
                    ),
                    MenuItem::separator("s-sep2"),
                    MenuItem::item("copy-name", i18n::t("services.menu.copyName")),
                    MenuItem::item("delete", i18n::t("common.delete")),
                ],
                move |k: Key| cb.call((svc_name.clone(), k.as_str().unwrap_or("").to_owned())),
            );

            Border::new()
                .background(argb(bg))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(14.0, 5.0, 16.0, 5.0))
                .on_pointer_pressed(move |_| sel_cb.call(svc_name_sel.clone()))
                .content(
                    Grid::new().columns(cols).column_spacing(10.0).children((
                        cell_text(s.display_name.clone(), 0, false, false, pal.ink),
                        cell_text(s.name.clone(), 1, false, true, pal.ink2),
                        status_dot_cell(state_text, dot_color, 2, pal.ink),
                        cell_text(start_text, 3, false, false, pal.ink2),
                        cell_text(pid_text, 4, true, true, pal.ink2),
                        cell_text(
                            s.description.as_deref().unwrap_or("").to_owned(),
                            5,
                            false,
                            false,
                            pal.ink3,
                        ),
                    )),
                )
                .menu(menu)
        },
    );

    let summary_text = i18n::t("services.summary")
        .replace("{running}", &running_count.to_string())
        .replace("{total}", &total_count.to_string());
    let footer = list_footer(&summary_text, &i18n::t("services.manageHint"), pal);

    let table_area = Grid::new()
        .grid_row(1)
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            header,
            ScrollViewer::new()
                .grid_row(1)
                .content(ItemsRepeater::new().virtual_source(source)),
        ));

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((filter_bar, table_area, footer))
        .into()
}

pub fn build_startup_page<C: Component<Message = Message>>(
    state: &ListsState,
    icon_cache: Rc<RefCell<process_icons::ProcessIconCache>>,
    query: &str,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let filter_bar = Border::new()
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
                        .spacing(6.0)
                        .children((
                            filter_btn(
                                &i18n::t("startup.locationFilter.all"),
                                state.startup_filter == StartupFilter::All,
                                cx.message(Message::SetStartupFilter(StartupFilter::All)),
                            ),
                            filter_btn(
                                &i18n::t("startup.locationFilter.registry"),
                                state.startup_filter == StartupFilter::Registry,
                                cx.message(Message::SetStartupFilter(StartupFilter::Registry)),
                            ),
                            filter_btn(
                                &i18n::t("startup.locationFilter.folder"),
                                state.startup_filter == StartupFilter::Folder,
                                cx.message(Message::SetStartupFilter(StartupFilter::Folder)),
                            ),
                            filter_btn(
                                &i18n::t("startup.locationFilter.package"),
                                state.startup_filter == StartupFilter::Package,
                                cx.message(Message::SetStartupFilter(StartupFilter::Package)),
                            ),
                            filter_btn(
                                &i18n::t("startup.locationFilter.task"),
                                state.startup_filter == StartupFilter::Task,
                                cx.message(Message::SetStartupFilter(StartupFilter::Task)),
                            ),
                        )),
                    Border::new().grid_column(1),
                    Button::new()
                        .grid_column(2)
                        .automation_name(i18n::t("shell.page.startup"))
                        .style(ButtonStyle::Subtle)
                        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                        .content(FontIcon::new().glyph(glyph::REFRESH).font_size(12.0))
                        .on_click(cx.message(Message::RefreshStartup)),
                )),
        );

    if !state.startup_loaded {
        return Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((filter_bar, centered_msg(&i18n::t("startup.loading"), pal)))
            .into();
    }

    let enabled_count = state.startup.iter().filter(|it| it.enabled).count();
    let total_count = state.startup.len();

    let q = query.trim().to_ascii_lowercase();
    let filtered: Rc<Vec<StartupItem>> = Rc::new(
        state
            .startup
            .iter()
            .filter(|it| match state.startup_filter {
                StartupFilter::All => true,
                StartupFilter::Registry => it.location.contains("Run"),
                StartupFilter::Folder => it.location.contains("Folder"),
                StartupFilter::Package => it.location == "package",
                StartupFilter::Task => it.location.contains("Task"),
            })
            .filter(|it| {
                q.is_empty()
                    || it.name.to_ascii_lowercase().contains(&q)
                    || it.command.to_ascii_lowercase().contains(&q)
                    || it
                        .publisher
                        .as_deref()
                        .is_some_and(|p| p.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect(),
    );

    let sw = state.startup_col_widths;
    let cols = [
        GridLength::Pixel(sw[0]),
        GridLength::Pixel(sw[1]),
        GridLength::Pixel(sw[2]),
        GridLength::Pixel(sw[3]),
        GridLength::Pixel(sw[4]),
        GridLength::Pixel(sw[5]),
        GridLength::STAR,
    ];
    let header = Border::new()
        .grid_row(0)
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(14.0, 6.0, 16.0, 6.0))
        .content(
            Grid::new().columns(cols).column_spacing(10.0).children((
                resizable_head(col_head(&i18n::t("common.name"), 0, false, pal), 0, ResizeTable::Startup, sw[0], 110.0, 500.0, pal, cx),
                resizable_head(col_head(&i18n::t("startup.column.publisher"), 0, false, pal), 1, ResizeTable::Startup, sw[1], 80.0, 360.0, pal, cx),
                resizable_head(col_head(&i18n::t("common.status"), 0, false, pal), 2, ResizeTable::Startup, sw[2], 90.0, 200.0, pal, cx),
                resizable_head(col_head(&i18n::t("startup.column.trigger"), 0, false, pal), 3, ResizeTable::Startup, sw[3], 76.0, 240.0, pal, cx),
                resizable_head(col_head(&i18n::t("startup.column.location"), 0, false, pal), 4, ResizeTable::Startup, sw[4], 100.0, 320.0, pal, cx),
                resizable_head(col_head(&i18n::t("common.command"), 0, false, pal), 5, ResizeTable::Startup, sw[5], 140.0, 900.0, pal, cx),
            )),
        );

    let rows = filtered.clone();
    let keys = filtered.clone();
    let menu_cb = cx.callback(|(id, action): (String, String)| Message::StartupMenuAction {
        id,
        action,
    });

    let source = VirtualSource::new(
        state.startup_rev,
        rows.len(),
        move |i| hash_str(&keys[i].id),
        move |i| {
            let it = &rows[i];
            let bg = if i % 2 == 1 { pal.layer } else { 0 };
            let loc_txt = i18n::t(&format!("startup.location.{}", it.location));
            let trigger_txt = if it.triggers.is_empty() {
                i18n::t("startup.trigger.logon")
            } else {
                it.triggers
                    .iter()
                    .map(|t| i18n::t(&format!("startup.trigger.{t}")))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let item_id = it.id.clone();
            let toggle_id = it.id.clone();
            let cb = menu_cb.clone();
            let toggle_cb = menu_cb.clone();
            let toggle_key = if it.enabled { "disable" } else { "enable" };
            let toggle_lbl = if it.enabled {
                i18n::t("common.disable")
            } else {
                i18n::t("common.enable")
            };
            let switch_a11y = if it.enabled {
                i18n::t("startup.toggle.disable").replace("{name}", &it.name)
            } else {
                i18n::t("startup.toggle.enable").replace("{name}", &it.name)
            };
            let menu = Menu::new(
                [
                    MenuItem::item(toggle_key, toggle_lbl),
                    MenuItem::separator("st-sep"),
                    MenuItem::item("copy-cmd", i18n::t("startup.menu.copyCommand")),
                    MenuItem::item("reveal", i18n::t("common.openFileLocation")),
                    MenuItem::item("delete", i18n::t("common.delete")),
                ],
                move |k: Key| cb.call((item_id.clone(), k.as_str().unwrap_or("").to_owned())),
            );

            let exe_icon = it
                .path
                .as_deref()
                .and_then(|p| icon_cache.borrow_mut().get_or_extract(p));
            let name_cell = icon_name_cell(exe_icon, it.name.clone(), 0, pal);

            let status_switch = Border::new()
                .grid_column(2)
                .vertical_alignment(VerticalAlignment::Center)
                .content(
                    ToggleSwitch::new()
                        .automation_name(switch_a11y)
                        .is_on(it.enabled)
                        .is_enabled(it.blocked.is_none())
                        .on_toggled(move |on: bool| {
                            toggle_cb.call((
                                toggle_id.clone(),
                                if on { "enable" } else { "disable" }.to_owned(),
                            ));
                        }),
                );

            Border::new()
                .background(argb(bg))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(14.0, 4.0, 16.0, 4.0))
                .content(
                    Grid::new().columns(cols).column_spacing(10.0).children((
                        name_cell,
                        cell_text(
                            it.publisher.as_deref().unwrap_or("—").to_owned(),
                            1,
                            false,
                            false,
                            pal.ink2,
                        ),
                        status_switch,
                        cell_text(trigger_txt, 3, false, false, pal.ink2),
                        cell_text(loc_txt, 4, false, false, pal.ink2),
                        cell_text(it.command.clone(), 5, false, true, pal.ink3),
                    )),
                )
                .menu(menu)
        },
    );

    let summary_text = i18n::t("startup.summary")
        .replace("{enabled}", &enabled_count.to_string())
        .replace("{total}", &total_count.to_string());
    let footer = list_footer(&summary_text, &i18n::t("startup.note"), pal);

    let table_area = Grid::new()
        .grid_row(1)
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            header,
            ScrollViewer::new()
                .grid_row(1)
                .content(ItemsRepeater::new().virtual_source(source)),
        ));

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((filter_bar, table_area, footer))
        .into()
}

pub fn build_network_page<C: Component<Message = Message>>(
    state: &ListsState,
    snapshot: Option<&Arc<Snapshot>>,
    icon_cache: Rc<RefCell<process_icons::ProcessIconCache>>,
    query: &str,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let filter_bar = Border::new()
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
                        .spacing(6.0)
                        .children((
                            filter_btn(
                                &i18n::t("connections.filter.all.label"),
                                state.conn_filter == ConnFilter::All,
                                cx.message(Message::SetConnFilter(ConnFilter::All)),
                            ),
                            filter_btn(
                                &i18n::t("connections.filter.listen.label"),
                                state.conn_filter == ConnFilter::Listen,
                                cx.message(Message::SetConnFilter(ConnFilter::Listen)),
                            ),
                            filter_btn(
                                &i18n::t("connections.filter.established.label"),
                                state.conn_filter == ConnFilter::Established,
                                cx.message(Message::SetConnFilter(ConnFilter::Established)),
                            ),
                            filter_btn(
                                &i18n::t("connections.protocolFilter.udp"),
                                state.conn_filter == ConnFilter::Udp,
                                cx.message(Message::SetConnFilter(ConnFilter::Udp)),
                            ),
                        )),
                    Border::new().grid_column(1),
                    StackPanel::new()
                        .grid_column(2)
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .children((
                            icon_toggle_btn(
                                glyph::LIST,
                                &i18n::t("shell.viewMode.list.label"),
                                state.conn_view == ConnectionView::List,
                                cx.message(Message::SetConnView(ConnectionView::List)),
                            ),
                            icon_toggle_btn(
                                glyph::APPS,
                                &i18n::t("shell.viewMode.apps.label"),
                                state.conn_view == ConnectionView::Apps,
                                cx.message(Message::SetConnView(ConnectionView::Apps)),
                            ),
                            icon_toggle_btn(
                                if state.conn_hide_system {
                                    glyph::EYE_OFF
                                } else {
                                    glyph::EYE
                                },
                                &i18n::t("processes.visibility.toggle"),
                                state.conn_hide_system,
                                cx.message(Message::ToggleConnHideSystem),
                            ),
                            Button::new()
                                .automation_name(i18n::t("shell.page.network"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                                .content(FontIcon::new().glyph(glyph::REFRESH).font_size(12.0))
                                .on_click(cx.message(Message::RefreshConnections)),
                        )),
                )),
        );

    if !state.connections_loaded {
        return Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((filter_bar, centered_msg(&i18n::t("connections.loading"), pal)))
            .into();
    }

    let pid_info: HashMap<u32, (String, Option<String>)> = snapshot
        .map(|s| {
            s.processes
                .iter()
                .map(|p| {
                    (
                        p.pid,
                        (
                            p.name.to_string(),
                            p.path.as_deref().map(str::to_owned),
                        ),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let listen_count = state
        .connections
        .iter()
        .filter(|c| c.state == Some("listen"))
        .count();
    let est_count = state
        .connections
        .iter()
        .filter(|c| c.state == Some("established"))
        .count();
    let udp_count = state
        .connections
        .iter()
        .filter(|c| c.protocol == "udp")
        .count();

    let q = query.trim().to_ascii_lowercase();
    let mut filtered_vec: Vec<(String, Option<String>, Connection)> = state
        .connections
        .iter()
        .filter(|c| !state.conn_hide_system || c.pid > 4)
        .filter(|c| match state.conn_filter {
            ConnFilter::All => true,
            ConnFilter::Listen => c.state == Some("listen"),
            ConnFilter::Established => c.state == Some("established"),
            ConnFilter::Udp => c.protocol == "udp",
        })
        .filter_map(|c| {
            let (pname, exe_path) = pid_info
                .get(&c.pid)
                .cloned()
                .unwrap_or_else(|| (format!("PID {}", c.pid), None));
            let matches = q.is_empty()
                || pname.to_ascii_lowercase().contains(&q)
                || c.pid.to_string().contains(&q)
                || c.local_address.to_ascii_lowercase().contains(&q)
                || c.local_port.to_string().contains(&q)
                || c.remote_address
                    .as_deref()
                    .is_some_and(|r| r.to_ascii_lowercase().contains(&q))
                || c.remote_port.is_some_and(|p| p.to_string().contains(&q));
            matches.then(|| (pname, exe_path, c.clone()))
        })
        .collect();

    if state.conn_view == ConnectionView::Apps {
        filtered_vec.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.local_port.cmp(&b.2.local_port)));
    }
    let filtered = Rc::new(filtered_vec);

    let cw = state.conn_col_widths;
    let cols = [
        GridLength::Pixel(cw[0]),
        GridLength::Pixel(cw[1]),
        GridLength::Pixel(cw[2]),
        GridLength::Pixel(cw[3]),
        GridLength::Pixel(cw[4]),
        GridLength::Pixel(cw[5]),
        GridLength::Pixel(cw[6]),
        GridLength::Pixel(cw[7]),
        GridLength::STAR,
    ];
    let header = Border::new()
        .grid_row(0)
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .padding(Thickness::new(14.0, 6.0, 16.0, 6.0))
        .content(
            Grid::new().columns(cols).column_spacing(10.0).children((
                resizable_head(col_head(&i18n::t("connections.column.process"), 0, false, pal), 0, ResizeTable::Network, cw[0], 100.0, 420.0, pal, cx),
                resizable_head(col_head(&i18n::t("processes.column.pid.label"), 0, true, pal), 1, ResizeTable::Network, cw[1], 56.0, 140.0, pal, cx),
                resizable_head(col_head(&i18n::t("connections.column.protocol"), 0, false, pal), 2, ResizeTable::Network, cw[2], 64.0, 160.0, pal, cx),
                resizable_head(col_head(&i18n::t("connections.column.localAddress"), 0, false, pal), 3, ResizeTable::Network, cw[3], 90.0, 420.0, pal, cx),
                resizable_head(col_head(&i18n::t("connections.column.localPort"), 0, true, pal), 4, ResizeTable::Network, cw[4], 56.0, 140.0, pal, cx),
                resizable_head(col_head(&i18n::t("connections.column.remoteAddress"), 0, false, pal), 5, ResizeTable::Network, cw[5], 90.0, 420.0, pal, cx),
                resizable_head(col_head(&i18n::t("connections.column.remotePort"), 0, true, pal), 6, ResizeTable::Network, cw[6], 56.0, 140.0, pal, cx),
                resizable_head(col_head(&i18n::t("common.status"), 0, false, pal), 7, ResizeTable::Network, cw[7], 84.0, 220.0, pal, cx),
            )),
        );

    let rows = filtered.clone();
    let keys = filtered.clone();
    let menu_cb = cx.callback(|(conn, action): (Connection, String)| Message::ConnMenuAction {
        conn,
        action,
    });

    let source = VirtualSource::new(
        state.connections_rev,
        rows.len(),
        move |i| {
            let c = &keys[i].2;
            hash_str(&format!(
                "{i}:{}:{}:{}:{}:{:?}:{:?}",
                c.pid, c.protocol, c.local_address, c.local_port, c.remote_address, c.remote_port
            ))
        },
        move |i| {
            let (pname, exe_path, c) = &rows[i];
            let bg = if i % 2 == 1 { pal.layer } else { 0 };
            let proto_base = if c.protocol == "udp" {
                i18n::t("connections.protocolFilter.udp")
            } else {
                i18n::t("connections.protocolFilter.tcp")
            };
            let state_txt = c
                .state
                .map(|st| i18n::t(&format!("connections.state.{st}")))
                .unwrap_or_else(|| "—".into());
            let state_dot_color = match c.state {
                Some("listen") => pal.accent,
                Some("established") => pal.net,
                Some("timeWait") | Some("closeWait") | Some("finWait1") | Some("finWait2") => {
                    pal.io
                }
                _ => pal.ink3,
            };
            let conn_clone = c.clone();
            let cb = menu_cb.clone();
            let can_close = c.protocol == "tcp" && !c.ipv6 && c.remote_address.is_some();
            let mut items = vec![
                MenuItem::item("copy-local", i18n::t("connections.menu.copyLocal")),
                MenuItem::item("copy-remote", i18n::t("connections.menu.copyRemote")),
                MenuItem::item("go-process", i18n::t("common.goToProcess")),
            ];
            if can_close {
                items.push(MenuItem::separator("c-sep"));
                items.push(MenuItem::item("close-conn", i18n::t("connections.menu.close")));
            }
            let menu = Menu::new(items, move |k: Key| {
                cb.call((conn_clone.clone(), k.as_str().unwrap_or("").to_owned()));
            });

            let proc_icon = exe_path
                .as_deref()
                .and_then(|p| icon_cache.borrow_mut().get_or_extract(p));
            let proto_cell = protocol_cell(proto_base, c.ipv6, 2, pal);

            Border::new()
                .background(argb(bg))
                .border_brush(argb(pal.stroke))
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .padding(Thickness::new(14.0, 5.0, 16.0, 5.0))
                .content(
                    Grid::new().columns(cols).column_spacing(10.0).children((
                        icon_name_cell(proc_icon, pname.clone(), 0, pal),
                        cell_text(c.pid.to_string(), 1, true, true, pal.ink2),
                        proto_cell,
                        cell_text(c.local_address.clone(), 3, false, true, pal.ink2),
                        cell_text(c.local_port.to_string(), 4, true, true, pal.ink2),
                        cell_text(
                            c.remote_address.as_deref().unwrap_or("—").to_owned(),
                            5,
                            false,
                            true,
                            pal.ink2,
                        ),
                        cell_text(
                            c.remote_port
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "—".into()),
                            6,
                            true,
                            true,
                            pal.ink2,
                        ),
                        if c.state.is_some() {
                            status_dot_cell(state_txt, state_dot_color, 7, pal.ink2)
                        } else {
                            cell_text(state_txt, 7, false, false, pal.ink3)
                        },
                    )),
                )
                .menu(menu)
        },
    );

    let summary_text = format!(
        "{} {}  ·  {} {}  ·  {} {}",
        i18n::t("connections.filter.listen.label"),
        listen_count,
        i18n::t("connections.filter.established.label"),
        est_count,
        i18n::t("connections.protocolFilter.udp"),
        udp_count
    );
    let footer = list_footer(&summary_text, &i18n::t("connections.note"), pal);

    let table_area = Grid::new()
        .grid_row(1)
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            header,
            ScrollViewer::new()
                .grid_row(1)
                .content(ItemsRepeater::new().virtual_source(source)),
        ));

    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .children((filter_bar, table_area, footer))
        .into()
}

fn resizable_head<C: Component<Message = Message>>(
    inner: View,
    col_idx: usize,
    table: ResizeTable,
    cur_w: f64,
    min_w: f64,
    max_w: f64,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let key = col_idx.to_string();
    let cb = cx.callback(move |_: PointerEventInfo| Message::BeginColResize {
        table,
        key: key.clone(),
        start_width: cur_w,
        min_w,
        max_w,
    });
    let grip = Border::new()
        .grid_column(1)
        .width(10.0)
        .height(24.0)
        .background(argb(0x0100_0000))
        .vertical_alignment(VerticalAlignment::Center)
        .on_pointer_pressed(move |info| cb.call(info))
        .content(
            Border::new()
                .width(1.0)
                .height(14.0)
                .background(argb(pal.stroke_strong))
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center),
        );
    Grid::new()
        .grid_column(col_idx as i32)
        .columns([GridLength::STAR, GridLength::Pixel(10.0)])
        .children((inner, grip))
        .into()
}

fn filter_btn(label: &str, active: bool, on_click: Callback<()>) -> View {
    Button::new()
        .automation_name(label)
        .style(if active {
            ButtonStyle::Accent
        } else {
            ButtonStyle::Subtle
        })
        .padding(Thickness::new(9.0, 4.0, 9.0, 4.0))
        .content(label)
        .on_click(on_click)
        .into()
}

fn icon_toggle_btn(icon: &str, label: &str, active: bool, on_click: Callback<()>) -> View {
    Button::new()
        .automation_name(label)
        .style(if active {
            ButtonStyle::Accent
        } else {
            ButtonStyle::Subtle
        })
        .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
        .content(FontIcon::new().glyph(icon).font_size(12.0))
        .on_click(on_click)
        .into()
}

fn sort_col_head(
    text: &str,
    col: i32,
    right: bool,
    active: bool,
    desc: bool,
    pal: Palette,
    on_click: Callback<()>,
) -> View {
    let label = if active {
        format!("{text} {}", if desc { "▼" } else { "▲" })
    } else {
        text.to_owned()
    };
    Button::new()
        .grid_column(col)
        .automation_name(text)
        .style(ButtonStyle::Subtle)
        .padding(Thickness::new(2.0, 2.0, 2.0, 2.0))
        .horizontal_alignment(if right {
            HorizontalAlignment::Right
        } else {
            HorizontalAlignment::Stretch
        })
        .horizontal_content_alignment(if right {
            HorizontalAlignment::Right
        } else {
            HorizontalAlignment::Left
        })
        .content(
            TextBlock::new()
                .text(label)
                .font_family(SANS)
                .font_size(12.0)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .foreground(argb(if active { pal.ink } else { pal.ink2 })),
        )
        .on_click(on_click)
        .into()
}

fn status_dot_cell(text: String, dot_color: u32, col: i32, ink_color: u32) -> View {
    StackPanel::new()
        .grid_column(col)
        .orientation(Orientation::Horizontal)
        .spacing(6.0)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            Border::new()
                .width(7.0)
                .height(7.0)
                .corner_radius(4.0)
                .background(argb(dot_color))
                .vertical_alignment(VerticalAlignment::Center),
            TextBlock::new()
                .text(text)
                .font_family(SANS)
                .font_size(12.5)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .foreground(argb(ink_color))
                .vertical_alignment(VerticalAlignment::Center),
        ))
        .into()
}

fn icon_name_cell(icon_img: Option<EncodedImage>, name: String, col: i32, pal: Palette) -> View {
    let icon_view: View = if let Some(img) = icon_img {
        Image::new()
            .width(16.0)
            .height(16.0)
            .vertical_alignment(VerticalAlignment::Center)
            .source_data(img)
            .into()
    } else {
        FontIcon::new()
            .glyph(glyph::APPS)
            .font_size(13.0)
            .foreground(argb(pal.ink3))
            .vertical_alignment(VerticalAlignment::Center)
            .into()
    };
    StackPanel::new()
        .grid_column(col)
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            icon_view,
            TextBlock::new()
                .text(name)
                .font_family(SANS)
                .font_size(12.5)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .foreground(argb(pal.ink))
                .vertical_alignment(VerticalAlignment::Center),
        ))
        .into()
}

fn protocol_cell(base: String, ipv6: bool, col: i32, pal: Palette) -> View {
    if !ipv6 {
        return cell_text(base, col, false, true, pal.ink2);
    }
    StackPanel::new()
        .grid_column(col)
        .orientation(Orientation::Horizontal)
        .spacing(5.0)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            TextBlock::new()
                .text(base)
                .font_family(MONO)
                .font_size(11.5)
                .foreground(argb(pal.ink2))
                .vertical_alignment(VerticalAlignment::Center),
            Border::new()
                .background(argb(pal.control))
                .border_brush(argb(pal.stroke))
                .border_thickness(1.0)
                .corner_radius(3.0)
                .padding(Thickness::new(4.0, 0.0, 4.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .content(
                    TextBlock::new()
                        .text("v6")
                        .font_family(MONO)
                        .font_size(10.0)
                        .foreground(argb(pal.accent)),
                ),
        ))
        .into()
}

fn list_footer(summary: &str, hint: &str, pal: Palette) -> View {
    Border::new()
        .grid_row(2)
        .background(argb(pal.layer))
        .border_brush(argb(pal.stroke))
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(14.0, 6.0, 16.0, 6.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR])
                .column_spacing(16.0)
                .children((
                    TextBlock::new()
                        .grid_column(0)
                        .text(summary)
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.ink2))
                        .vertical_alignment(VerticalAlignment::Center),
                    TextBlock::new()
                        .grid_column(1)
                        .text(hint)
                        .font_family(SANS)
                        .font_size(11.5)
                        .text_trimming(TextTrimming::CharacterEllipsis)
                        .foreground(argb(pal.ink3))
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .vertical_alignment(VerticalAlignment::Center),
                )),
        )
        .into()
}

fn col_head(text: &str, col: i32, right: bool, pal: Palette) -> View {
    let mut tb = TextBlock::new()
        .grid_column(col)
        .text(text)
        .font_family(SANS)
        .font_size(12.0)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .foreground(argb(pal.ink2));
    if right {
        tb = tb.horizontal_alignment(HorizontalAlignment::Right);
    }
    tb.into()
}

fn cell_text(text: String, col: i32, right: bool, mono: bool, color: u32) -> View {
    let mut tb = TextBlock::new()
        .grid_column(col)
        .text(text)
        .font_family(if mono { MONO } else { SANS })
        .font_size(if mono { 11.5 } else { 12.5 })
        .text_trimming(TextTrimming::CharacterEllipsis)
        .foreground(argb(color))
        .vertical_alignment(VerticalAlignment::Center);
    if right {
        tb = tb.horizontal_alignment(HorizontalAlignment::Right);
    }
    tb.into()
}

fn centered_msg(msg: &str, pal: Palette) -> View {
    Border::new()
        .grid_row(1)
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

fn hash_str(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
