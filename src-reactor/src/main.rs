#![windows_subsystem = "windows"]

mod actions;
mod charts;
mod cli;
mod components_ui;
mod dialogs;
mod history_ui;
mod host_lifecycle;
mod i18n;
mod icons;
mod lists_ui;
mod message;
mod pages;
mod perf_charts;
mod performance_ui;
mod process_icons;
mod processes_state;
mod processes_ui;
mod regional;
mod sampler_bridge;
mod settings_ui;
mod shell_monitors;
mod theme;
mod window_picker;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use argus_core::Snapshot;
use argus_core::actions::Priority;
use argus_core::app_windows::WindowAction;
use argus_core::inspector::Kind as InspectKind;
use argus_core::process::{CpuSets, IoPriority, MemoryPriority};
use argus_core::services::{ServiceAction, ServiceCatalog, StartType};
use argus_view_logic::columns;
use argus_view_logic::page::Page;
use argus_view_logic::views::{CpuMode, ProcessView};
use argus_view_logic::visibility;
use windows_canvas::Invalidator;
use windows_reactor::*;

use cli::Options;
use components_ui::ComponentsState;
use history_ui::HistoryState;
use host_lifecycle::{GlobalHotkey, SingleInstanceGuard};
use icons::glyph;
use lists_ui::ListsState;
use message::{Message, ResizeTable};
use pages::{format_bytes, format_thousands, format_uptime};
use perf_charts::GlideClock;
use performance_ui::PerformanceState;
use process_icons::ProcessIconCache;
use processes_state::{ActiveDialog, ProcessesState, column_label, format_cell};
use sampler_bridge::SamplerBridge;
use settings_ui::SettingsState;
use shell_monitors::ShellMonitors;
use theme::{ThemeMode, argb, palette};

const MONO: &str = "Cascadia Mono";
const SANS: &str = "Segoe UI Variable Text";

const INTERVALS_MS: [u64; 4] = [500, 1000, 2000, 5000];
const GLIDE_INTERVAL_MS: u64 = 43;

/// Pre-started `SamplerBridge` spawned at the very start of `main()` in parallel with WinUI
/// `Application::Start` so the initial process snapshot arrives before or right as the window opens.
static EARLY_BRIDGE: Mutex<Option<SamplerBridge>> = Mutex::new(None);

#[derive(Clone)]
struct GlideInput {
    invalidator: Invalidator,
    active: bool,
}

impl PartialEq for GlideInput {
    fn eq(&self, other: &Self) -> bool {
        self.active == other.active
    }
}

/// Isolated ~28 Hz glide driver: invalidates ONLY `windows-canvas` surfaces at 36 ms when
/// live charts are visible and unpaused, with zero main-app XAML tree reconciliation overhead.
struct GlideDriver {
    invalidator: Invalidator,
    timer: Option<ComponentTimer>,
}

impl Component for GlideDriver {
    type Input = GlideInput;
    type Message = ();

    fn create(input: &Self::Input, cx: &ComponentContext<Self>) -> Self {
        Self {
            invalidator: input.invalidator.clone(),
            timer: Some(cx.set_timeout(Duration::from_millis(GLIDE_INTERVAL_MS), ())),
        }
    }

    fn update(&mut self, (): (), cx: &ComponentContext<Self>) {
        self.timer = None;
        if cx.input().active {
            self.invalidator.invalidate();
            self.timer = Some(cx.set_timeout(Duration::from_millis(GLIDE_INTERVAL_MS), ()));
        } else {
            self.timer = Some(cx.set_timeout(Duration::from_millis(250), ()));
        }
    }

    fn view(&self, _: &Self::Input, _: &mut ViewContext<Self>) -> View {
        Border::new().height(0.0).into()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct AppInput {
    initial_page: Page,
    identifier: String,
    test_mode: bool,
    hidden_test_mode: bool,
    prior_foreground: isize,
    stop_after_ms: Option<u64>,
}

struct ActiveColResize {
    table: ResizeTable,
    key: String,
    start_cursor_px: i32,
    dpi: f64,
    start_width: f64,
    min_w: f64,
    max_w: f64,
}

struct ArgusReactorApp {
    bridge: SamplerBridge,
    snapshot: Option<Arc<Snapshot>>,
    last_seq: u64,
    active_page: Page,
    nav_side: bool,
    search_query: String,
    search_box_ref: ElementRef<TextBox>,
    initial_focus_ref: ElementRef<Button>,
    initial_focus_done: bool,
    col_resize: Option<ActiveColResize>,
    resize_timer: Option<ComponentTimer>,
    processes: ProcessesState,
    performance: PerformanceState,
    lists: ListsState,
    history: HistoryState,
    settings: SettingsState,
    components: ComponentsState,
    monitors: ShellMonitors,
    hotkey: GlobalHotkey,
    chart_invalidator: Invalidator,
    glide_clock: Rc<RefCell<GlideClock>>,
    icon_cache: Rc<RefCell<ProcessIconCache>>,
    service_catalog: Arc<ServiceCatalog>,
    meta_store: Arc<argus_core::MetaStore>,
    theme: ThemeMode,
    high_contrast: bool,
    always_on_top: bool,
    paused: bool,
    refresh_index: usize,
    is_elevated: bool,
    test_mode: bool,
    hidden_test_mode: bool,
    prior_foreground: isize,
    demoted_once: bool,
    poll_timer: Option<ComponentTimer>,
    demote_timer: Option<ComponentTimer>,
    stop_timer: Option<ComponentTimer>,
}

impl ArgusReactorApp {
    fn schedule_poll(&mut self, cx: &ComponentContext<Self>) {
        self.poll_timer = Some(cx.set_timeout(Duration::from_millis(250), Message::PollSnapshot));
    }

    fn rebuild_processes(&mut self) {
        if let Some(snap) = &self.snapshot {
            self.processes.rebuild_rows(snap, &self.search_query);
        }
    }

    fn has_visible_charts(&self) -> bool {
        matches!(self.active_page, Page::Performance | Page::History)
            || (self.active_page == Page::Processes && self.processes.show_vitals)
    }

    fn release_inactive_page_state(&mut self, leaving: Page, entering: Page) {
        if leaving == entering {
            return;
        }
        let mut released = false;
        match leaving {
            Page::Services => {
                self.lists.services = Rc::new(Vec::new());
                self.lists.services_loaded = false;
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
                released = true;
            }
            Page::Startup => {
                self.lists.startup = Rc::new(Vec::new());
                self.lists.startup_loaded = false;
                self.lists.startup_rev = self.lists.startup_rev.wrapping_add(1);
                released = true;
            }
            Page::Network => {
                self.lists.connections = Rc::new(Vec::new());
                self.lists.connections_loaded = false;
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
                released = true;
            }
            Page::History => {
                self.history.persisted_series = None;
                self.history.persisted_table = None;
                released = true;
            }
            _ => {}
        }
        if released {
            let _ = host_lifecycle::compact_default_heap();
        }
    }

    fn ingest_snapshot(&mut self, snap: Arc<Snapshot>, warm_icons: bool) {
        self.last_seq = snap.seq;
        // Timeline::push expects milliseconds (NOT seconds!).
        let interval_ms = INTERVALS_MS[self.refresh_index] as f64;
        self.processes.timeline.push(&snap, interval_ms);
        self.glide_clock
            .borrow_mut()
            .on_sample(snap.timestamp as f64, interval_ms);
        if warm_icons {
            self.bridge.enable_history_deferred();
            self.icon_cache.borrow_mut().warm_paths(
                snap.processes.iter().filter_map(|p| p.path.as_deref()),
                20,
            );
            self.history.sample_watches(&snap);
            self.monitors.update_monitors(
                &snap,
                self.components.desktop_style,
                self.components.taskbar_style,
            );
        }
        self.snapshot = Some(snap);
        if self.active_page == Page::Processes {
            self.rebuild_processes();
        }
        if self.has_visible_charts() {
            self.chart_invalidator.invalidate();
        }
    }

    fn spawn_inspector(
        &self,
        target: actions::ProcessTarget,
        kind: InspectKind,
        cx: &ComponentContext<Self>,
    ) {
        let completion = cx.completion();
        std::thread::spawn(move || {
            let report = actions::inspect_process(target.pid, target.create_time, kind);
            let _ = completion.complete_with(move || Message::InspectorReportReady(report));
        });
    }

    fn run_bg_action(
        &self,
        cx: &ComponentContext<Self>,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        let completion = cx.completion();
        std::thread::spawn(move || {
            let (message, is_error) = match work() {
                Ok(msg) => (msg, false),
                Err(err) => (err, true),
            };
            let _ = completion.complete_with(move || Message::ActionFinished { message, is_error });
        });
    }

    fn trigger_services_load(&self, cx: &ComponentContext<Self>) {
        let catalog = self.service_catalog.clone();
        let completion = cx.completion();
        std::thread::spawn(move || {
            let list = catalog.list().unwrap_or_default();
            let _ = completion.complete_with(move || Message::ServicesLoaded(list));
        });
    }

    fn trigger_startup_load(&self, cx: &ComponentContext<Self>) {
        let meta = self.meta_store.clone();
        let completion = cx.completion();
        std::thread::spawn(move || {
            let list = argus_core::startup::list(&meta);
            let _ = completion.complete_with(move || Message::StartupLoaded(list));
        });
    }

    fn trigger_connections_load(&self, cx: &ComponentContext<Self>) {
        let completion = cx.completion();
        std::thread::spawn(move || {
            let list = argus_core::connections::list();
            let _ = completion.complete_with(move || Message::ConnectionsLoaded(list));
        });
    }

    fn ensure_page_data(&self, page: Page, cx: &ComponentContext<Self>) {
        match page {
            Page::Services if !self.lists.services_loaded => self.trigger_services_load(cx),
            Page::Startup if !self.lists.startup_loaded => self.trigger_startup_load(cx),
            Page::Network if !self.lists.connections_loaded => self.trigger_connections_load(cx),
            _ => {}
        }
    }
}

/// Maps window, navigation, and table keyboard shortcuts to application messages.
fn map_shortcut(info: KeyEventInfo, active_page: Page, has_dialog: bool) -> Option<Message> {
    let ctrl = info.modifiers.contains(InputModifiers::CONTROL);
    let shift = info.modifiers.contains(InputModifiers::SHIFT);
    let alt = info.modifiers.contains(InputModifiers::ALT);

    if info.key == VirtualKey::ESCAPE {
        return Some(Message::ClearSelectionOrDialog);
    }
    if has_dialog {
        return None;
    }

    if ctrl && !alt {
        match info.key.0 {
            0x09 => return Some(Message::CyclePage(shift)),
            0x46 if !shift => return Some(Message::FocusSearch),
            0x4E if !shift => return Some(Message::OpenRunTask),
            0x41 if !shift && active_page == Page::Processes => return Some(Message::SelectAllRows),
            0x43 if active_page == Page::Processes => {
                return Some(Message::CopySelected { detailed: shift });
            }
            k @ 0x31..=0x39 if !shift => {
                let idx = (k - 0x31) as usize;
                return Page::ALL.get(idx).copied().map(Message::SelectPage);
            }
            k @ 0x61..=0x69 if !shift => {
                let idx = (k - 0x61) as usize;
                return Page::ALL.get(idx).copied().map(Message::SelectPage);
            }
            _ => {}
        }
    }

    if alt && !ctrl && !shift && info.key.0 == 0x45 && active_page == Page::Processes {
        return Some(Message::OpenEndSelected { direct: false });
    }

    if !ctrl && !alt && !shift && info.key.0 == 0x74 {
        return Some(Message::RefreshNow);
    }

    if active_page == Page::Processes && !ctrl && !alt {
        match info.key.0 {
            0x26 => return Some(Message::MoveSelection { delta: -1, extend: shift }),
            0x28 => return Some(Message::MoveSelection { delta: 1, extend: shift }),
            0x21 => return Some(Message::MoveSelection { delta: -15, extend: shift }),
            0x22 => return Some(Message::MoveSelection { delta: 15, extend: shift }),
            0x24 => return Some(Message::JumpSelection { to_end: false, extend: shift }),
            0x23 => return Some(Message::JumpSelection { to_end: true, extend: shift }),
            0x25 if !shift => return Some(Message::ExpandOrCollapseFocused(false)),
            0x27 if !shift => return Some(Message::ExpandOrCollapseFocused(true)),
            0x0D if !shift => return Some(Message::ToggleDetails),
            0x2E => return Some(Message::OpenEndSelected { direct: shift }),
            _ => {}
        }
    }

    if active_page == Page::History && !ctrl && !alt {
        match info.key.0 {
            0x25 => return Some(Message::HistoryPan(if shift { 10 } else { 2 })),
            0x27 => return Some(Message::HistoryPan(if shift { -10 } else { -2 })),
            0x21 => return Some(Message::HistoryPan(15)),
            0x22 => return Some(Message::HistoryPan(-15)),
            0x24 => return Some(Message::HistoryJumpEdge(false)),
            0x23 => return Some(Message::HistoryJumpEdge(true)),
            0xBB | 0x6B => return Some(Message::HistoryZoom(1.5)), // +
            0xBD | 0x6D => return Some(Message::HistoryZoom(0.67)), // -
            0x30 | 0x60 => return Some(Message::HistoryResetView), // 0
            _ => {}
        }
    }

    None
}

impl Component for ArgusReactorApp {
    type Input = AppInput;
    type Message = Message;

    fn create(input: &AppInput, cx: &ComponentContext<Self>) -> Self {
        let refresh_index = 1;
        let bridge = EARLY_BRIDGE
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .unwrap_or_else(|| {
                SamplerBridge::start(
                    Duration::from_millis(INTERVALS_MS[refresh_index]),
                    &input.identifier,
                    !input.test_mode,
                )
            });
        let demote_timer = if input.test_mode {
            Some(cx.set_timeout(Duration::from_millis(60), Message::DemoteTestWindow))
        } else {
            None
        };
        let stop_timer = input
            .stop_after_ms
            .map(|ms| cx.set_timeout(Duration::from_millis(ms), Message::StopAfterElapsed));
        let mut app = Self {
            bridge,
            snapshot: None,
            last_seq: 0,
            active_page: input.initial_page,
            nav_side: false,
            search_query: String::new(),
            search_box_ref: ElementRef::new(),
            initial_focus_ref: ElementRef::new(),
            initial_focus_done: false,
            col_resize: None,
            resize_timer: None,
            processes: ProcessesState::default(),
            performance: PerformanceState::default(),
            lists: ListsState::default(),
            history: HistoryState::default(),
            settings: SettingsState::default(),
            components: ComponentsState::default(),
            monitors: ShellMonitors::default(),
            hotkey: GlobalHotkey::default(),
            chart_invalidator: Invalidator::new(),
            glide_clock: Rc::new(RefCell::new(GlideClock::default())),
            icon_cache: Rc::new(RefCell::new(ProcessIconCache::default())),
            service_catalog: Arc::new(ServiceCatalog::default()),
            meta_store: argus_core::MetaStore::new(),
            theme: ThemeMode::Dark,
            high_contrast: theme::is_high_contrast(),
            always_on_top: false,
            paused: false,
            refresh_index,
            is_elevated: argus_core::privilege::is_elevated(),
            test_mode: input.test_mode,
            hidden_test_mode: input.hidden_test_mode,
            prior_foreground: input.prior_foreground,
            demoted_once: false,
            poll_timer: None,
            demote_timer,
            stop_timer,
        };
        // If the pre-started sampler already delivered the first snapshot while WinUI was
        // initializing, ingest it immediately so frame 0 renders populated process rows.
        if let Some(snap) = app.bridge.latest() {
            app.ingest_snapshot(snap, false);
        } else {
            let completion = cx.completion();
            app.bridge.notify_on_first(move || {
                let _ = completion.complete_with(|| Message::PollSnapshot);
            });
        }
        app.schedule_poll(cx);
        app.ensure_page_data(input.initial_page, cx);
        if input.initial_page == Page::History {
            app.history.load_persisted(app.bridge.history_dir());
        }
        app
    }

    fn update(&mut self, msg: Message, cx: &ComponentContext<Self>) {
        match msg {
            Message::PollSnapshot => {
                if !self.initial_focus_done {
                    if self.initial_focus_ref.request_focus() {
                        self.initial_focus_done = true;
                    }
                }
                self.poll_timer = None;
                self.high_contrast = theme::is_high_contrast();
                let seq = self.bridge.latest_seq();
                if seq != self.last_seq
                    && let Some(snap) = self.bridge.latest()
                {
                    // Defer synchronous SHGetFileInfoW icon warming until after the very first
                    // process snapshot has rendered so Time-to-First-Populated-List stays minimal.
                    let warm_icons = self.snapshot.is_some();
                    self.ingest_snapshot(snap, warm_icons);
                } else if let Some(snap) = &self.snapshot {
                    // Defer history DB init and process icon warming to the quiet tick right
                    // after Frame 1 has painted so startup TTW/TTPL stay minimal.
                    self.bridge.enable_history_deferred();
                    self.icon_cache.borrow_mut().warm_paths(
                        snap.processes.iter().filter_map(|p| p.path.as_deref()),
                        20,
                    );
                }
                self.schedule_poll(cx);
            }
            Message::DemoteTestWindow => {
                self.demote_timer = None;
                if self.test_mode && !self.demoted_once {
                    if cli::demote_test_window_to_bottom(
                        self.prior_foreground,
                        self.hidden_test_mode,
                    ) {
                        self.demoted_once = true;
                    } else {
                        self.demote_timer = Some(
                            cx.set_timeout(Duration::from_millis(60), Message::DemoteTestWindow),
                        );
                    }
                }
            }
            Message::StopAfterElapsed => {
                self.stop_timer = None;
                self.bridge.shutdown();
                let _ = cx.close_window();
            }
            Message::RefreshNow => {
                self.bridge.refresh();
                match self.active_page {
                    Page::Services => self.trigger_services_load(cx),
                    Page::Startup => self.trigger_startup_load(cx),
                    Page::Network => self.trigger_connections_load(cx),
                    _ => {}
                }
            }
            Message::SelectPage(page) => {
                let prev = self.active_page;
                self.release_inactive_page_state(prev, page);
                self.active_page = page;
                if page == Page::Processes {
                    self.rebuild_processes();
                }
                self.ensure_page_data(page, cx);
                if page == Page::History {
                    self.bridge.enable_history_deferred();
                    self.history.load_persisted(self.bridge.history_dir());
                }
            }
            Message::CyclePage(back) => {
                let prev = self.active_page;
                let next = prev.cycle(back);
                self.release_inactive_page_state(prev, next);
                self.active_page = next;
                if next == Page::Processes {
                    self.rebuild_processes();
                }
                self.ensure_page_data(next, cx);
                if next == Page::History {
                    self.bridge.enable_history_deferred();
                    self.history.load_persisted(self.bridge.history_dir());
                }
            }
            Message::ToggleNavLayout => {
                self.nav_side = !self.nav_side;
            }
            Message::FocusSearch => {
                if !self.active_page.is_list() {
                    self.active_page = Page::Processes;
                }
                let _ = self.search_box_ref.request_focus();
            }
            Message::SearchChanged(q) => {
                self.search_query = q;
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
                self.lists.startup_rev = self.lists.startup_rev.wrapping_add(1);
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
                self.rebuild_processes();
            }
            Message::ToggleTheme => {
                self.theme = self.theme.toggle();
            }
            Message::ToggleAlwaysOnTop => {
                self.always_on_top = !self.always_on_top;
            }
            Message::TogglePause => {
                self.paused = !self.paused;
                self.glide_clock.borrow_mut().paused = self.paused;
                self.bridge.set_paused(self.paused);
            }
            Message::SetRefreshIndex(Some(idx)) => {
                if let Some(&ms) = INTERVALS_MS.get(idx) {
                    self.refresh_index = idx;
                    self.glide_clock.borrow_mut().interval_ms = ms as f64;
                    self.bridge.set_interval(Duration::from_millis(ms));
                }
            }
            Message::SetRefreshIndex(None) => {}
            Message::MoreMenuAction(action) => match action.as_str() {
                "run-task" => self.update(Message::OpenRunTask, cx),
                "file-lock" => self.update(Message::OpenFileLockDialog, cx),
                "export-csv" => self.update(Message::ExportCsv, cx),
                "columns" => self.update(Message::OpenColumnChooser, cx),
                "visibility" => self.update(Message::OpenVisibilityDialog, cx),
                "featured" => self.update(Message::OpenFeaturedDialog, cx),
                "toggle-vitals" => self.update(Message::ToggleVitals, cx),
                "toggle-nav" => self.update(Message::ToggleNavLayout, cx),
                "quick-panel" => self.update(Message::ToggleQuickPanel, cx),
                "quit" => self.update(Message::OpenCloseQuitDialog, cx),
                "restart-explorer" => {
                    if let Some(snap) = &self.snapshot
                        && let Some(p) = snap
                            .processes
                            .iter()
                            .find(|p| p.name.eq_ignore_ascii_case("explorer.exe"))
                    {
                        self.processes.active_dialog = Some(ActiveDialog::RestartExplorer {
                            target: actions::ProcessTarget {
                                pid: p.pid,
                                create_time: p.create_time,
                                name: p.name.to_string(),
                                path: p.path.as_deref().map(str::to_owned),
                            },
                        });
                    }
                }
                _ => {}
            },
            Message::SetProcessView(mode) => {
                self.processes.view_mode = mode;
                self.rebuild_processes();
            }
            Message::SetTreemapMode(mode) => {
                self.processes.treemap_mode = mode;
            }
            Message::SortBy(col) => {
                if self.processes.sort_col == col {
                    self.processes.sort_desc = !self.processes.sort_desc;
                } else {
                    self.processes.sort_col = col;
                    self.processes.sort_desc = true;
                }
                self.rebuild_processes();
            }
            Message::ToggleExpand(key) => {
                self.processes.toggle_expand(&key);
                self.rebuild_processes();
            }
            Message::ExpandAll => {
                if let Some(snap) = self.snapshot.clone() {
                    self.processes.expand_all(&snap);
                    self.rebuild_processes();
                }
            }
            Message::CollapseAll => {
                self.processes.collapse_all();
                self.rebuild_processes();
            }
            Message::ToggleFeaturedOnly => {
                self.processes.featured_only = !self.processes.featured_only;
                self.rebuild_processes();
            }
            Message::ToggleHideSystem => {
                self.processes.hide_system = !self.processes.hide_system;
                self.rebuild_processes();
            }
            Message::ToggleVitals => {
                self.processes.show_vitals = !self.processes.show_vitals;
            }
            Message::ToggleDetails => {
                self.processes.show_details = !self.processes.show_details;
            }
            Message::AdjustDetailsWidth(delta) => {
                self.processes.details_width =
                    (self.processes.details_width + delta).clamp(260.0, 560.0);
            }
            Message::BeginColResize {
                table,
                key,
                start_width,
                min_w,
                max_w,
            } => {
                let (start_cursor_px, dpi) = current_cursor_x_and_dpi();
                self.col_resize = Some(ActiveColResize {
                    table,
                    key,
                    start_cursor_px,
                    dpi,
                    start_width,
                    min_w,
                    max_w,
                });
                self.resize_timer = Some(cx.set_timeout(
                    Duration::from_millis(16),
                    Message::PollColResize,
                ));
            }
            Message::PollColResize => {
                let left_down = unsafe {
                    (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(
                        windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON.0 as i32,
                    ) as u16
                        & 0x8000)
                        != 0
                };
                if !left_down {
                    self.col_resize = None;
                    self.resize_timer = None;
                    return;
                }
                if let Some(ref r) = self.col_resize {
                    let (cur_px, _) = current_cursor_x_and_dpi();
                    let delta_dips = (cur_px - r.start_cursor_px) as f64 * 96.0 / r.dpi;
                    let new_w = (r.start_width + delta_dips).clamp(r.min_w, r.max_w).round();
                    match r.table {
                        ResizeTable::Processes => {
                            let prev = self.processes.col_widths.get(&r.key).copied();
                            if prev != Some(new_w) {
                                self.processes.col_widths.insert(r.key.clone(), new_w);
                                self.processes.revision = self.processes.revision.wrapping_add(1);
                            }
                        }
                        ResizeTable::Services => {
                            if let Ok(idx) = r.key.parse::<usize>()
                                && idx < self.lists.service_col_widths.len()
                                && (self.lists.service_col_widths[idx] - new_w).abs() >= 0.5
                            {
                                self.lists.service_col_widths[idx] = new_w;
                                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
                            }
                        }
                        ResizeTable::Startup => {
                            if let Ok(idx) = r.key.parse::<usize>()
                                && idx < self.lists.startup_col_widths.len()
                                && (self.lists.startup_col_widths[idx] - new_w).abs() >= 0.5
                            {
                                self.lists.startup_col_widths[idx] = new_w;
                                self.lists.startup_rev = self.lists.startup_rev.wrapping_add(1);
                            }
                        }
                        ResizeTable::Network => {
                            if let Ok(idx) = r.key.parse::<usize>()
                                && idx < self.lists.conn_col_widths.len()
                                && (self.lists.conn_col_widths[idx] - new_w).abs() >= 0.5
                            {
                                self.lists.conn_col_widths[idx] = new_w;
                                self.lists.connections_rev =
                                    self.lists.connections_rev.wrapping_add(1);
                            }
                        }
                        ResizeTable::History => {
                            if let Ok(idx) = r.key.parse::<usize>()
                                && idx < self.history.table_col_widths.len()
                            {
                                self.history.table_col_widths[idx] = new_w;
                            }
                        }
                    }
                    self.resize_timer = Some(cx.set_timeout(
                        Duration::from_millis(16),
                        Message::PollColResize,
                    ));
                }
            }
            Message::SelectRow { key, ctrl, shift } => {
                self.processes.select_row(&key, ctrl, shift);
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::SelectAllRows => {
                self.processes.select_all();
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::MoveSelection { delta, extend } => {
                self.processes.move_selection(delta, extend);
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::JumpSelection { to_end, extend } => {
                self.processes.jump_selection(to_end, extend);
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::ExpandOrCollapseFocused(expand) => {
                if let Some(key) = self.processes.focused_key.clone() {
                    let set = if self.processes.view_mode == ProcessView::Tree {
                        &mut self.processes.tree_expanded
                    } else {
                        &mut self.processes.expanded
                    };
                    if expand {
                        set.insert(key);
                    } else {
                        set.remove(&key);
                    }
                    self.rebuild_processes();
                }
            }
            Message::ClearSelectionOrDialog => {
                if self.processes.active_dialog.is_some() {
                    self.processes.active_dialog = None;
                } else if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.rebuild_processes();
                } else {
                    self.processes.selected_keys.clear();
                    self.processes.focused_key = None;
                    self.processes.revision = self.processes.revision.wrapping_add(1);
                }
            }
            Message::HeaderMenuAction { col, action } => match action.as_str() {
                "sort-desc" => {
                    self.processes.sort_col = col;
                    self.processes.sort_desc = true;
                    self.rebuild_processes();
                }
                "sort-asc" => {
                    self.processes.sort_col = col;
                    self.processes.sort_desc = false;
                    self.rebuild_processes();
                }
                "choose-columns" => self.update(Message::OpenColumnChooser, cx),
                "reset-columns" => {
                    self.processes.active_dialog = Some(ActiveDialog::Confirm {
                        title: i18n::t("processes.columns.reset"),
                        body: i18n::t("processes.columns.description"),
                        action_key: "reset-columns".into(),
                    });
                }
                _ => {}
            },
            Message::RowMenuAction { row_key, action } => {
                let targets = self.processes.targets_for_row(&row_key);
                let first = targets.first().cloned();
                match action.as_str() {
                    "end" if !targets.is_empty() => {
                        self.processes.active_dialog = Some(ActiveDialog::End { targets });
                    }
                    "end-tree" => {
                        if let Some(target) = first {
                            self.processes.active_dialog = Some(ActiveDialog::EndTree { target });
                        }
                    }
                    "restart-explorer" => {
                        if let Some(target) = first {
                            self.processes.active_dialog =
                                Some(ActiveDialog::RestartExplorer { target });
                        }
                    }
                    "suspend" | "resume" if !targets.is_empty() => {
                        self.processes.active_dialog = Some(ActiveDialog::Suspend {
                            targets,
                            suspend: action.as_str() == "suspend",
                        });
                    }
                    "efficiency-on" | "efficiency-off" if !targets.is_empty() => {
                        let on = action.as_str() == "efficiency-on";
                        self.run_bg_action(cx, move || {
                            actions::set_efficiency_mode(&targets, on)
                                .map(|n| format!("Efficiency mode updated ({n})"))
                        });
                    }
                    "priority-dialog" if !targets.is_empty() => {
                        let current_row = self
                            .processes
                            .rows
                            .iter()
                            .find(|r| r.key == row_key)
                            .and_then(|r| r.primary_process());
                        let base = current_row
                            .and_then(|p| argus_view_logic::model::priority_class(p))
                            .map(|cls| match cls {
                                "idle" => Priority::Idle,
                                "belowNormal" => Priority::BelowNormal,
                                "aboveNormal" => Priority::AboveNormal,
                                "high" => Priority::High,
                                "realtime" => Priority::Realtime,
                                _ => Priority::Normal,
                            })
                            .unwrap_or(Priority::Normal);
                        let io = current_row
                            .and_then(|p| p.io_priority)
                            .unwrap_or(IoPriority::Normal);
                        let mem = current_row
                            .and_then(|p| p.memory_priority)
                            .unwrap_or(MemoryPriority::Normal);
                        let cpu_sets = current_row
                            .and_then(|p| p.cpu_sets)
                            .filter(|s| s.settable())
                            .unwrap_or(CpuSets::All);
                        self.processes.active_dialog = Some(ActiveDialog::Priority {
                            targets,
                            base,
                            io,
                            mem,
                            cpu_sets,
                        });
                    }
                    "inspector" => {
                        if let Some(target) = first {
                            let t_clone = target.clone();
                            self.processes.active_dialog = Some(ActiveDialog::Inspector {
                                target,
                                kind: InspectKind::Handles,
                                report: None,
                            });
                            self.spawn_inspector(t_clone, InspectKind::Handles, cx);
                        }
                    }
                    "dump" => {
                        if let Some(target) = first {
                            self.run_bg_action(cx, move || {
                                actions::create_dump(&target)
                                    .map(|p| format!("Dump saved: {}", p.display()))
                            });
                        }
                    }
                    "debug" => {
                        if let Some(target) = first {
                            self.processes.active_dialog = Some(ActiveDialog::Debug { target });
                        }
                    }
                    "win-switch" | "win-front" | "win-min" | "win-max" | "win-close" => {
                        if let Some(target) = first {
                            let act = match action.as_str() {
                                "win-switch" | "win-front" => WindowAction::BringToFront,
                                "win-min" => WindowAction::Minimize,
                                "win-max" => WindowAction::Maximize,
                                _ => WindowAction::Close,
                            };
                            self.update(
                                Message::WindowControl {
                                    pid: target.pid,
                                    create_time: target.create_time,
                                    handle: None,
                                    action: act,
                                },
                                cx,
                            );
                        }
                    }
                    "toggle-featured" => {
                        if let Some(target) = first {
                            if self.processes.featured.has(&target.name) {
                                self.processes.featured.remove(&target.name);
                            } else {
                                self.processes.featured.add(&target.name);
                            }
                            self.rebuild_processes();
                        }
                    }
                    "edit-note" => {
                        if let Some(target) = first {
                            let existing = self
                                .processes
                                .notes
                                .get(&target.name)
                                .cloned()
                                .unwrap_or_default();
                            self.processes.active_dialog = Some(ActiveDialog::Note {
                                image_name: target.name,
                                text: existing,
                            });
                        }
                    }
                    "reveal" => {
                        if let Some(path) = first.and_then(|t| t.path) {
                            self.run_bg_action(cx, move || {
                                actions::reveal_in_explorer(&path).map(|()| path)
                            });
                        }
                    }
                    "copy-name" => {
                        if let Some(target) = first {
                            let _ = actions::copy_text_to_clipboard(&target.name);
                            self.processes.push_toast(i18n::t("common.copyName"), false);
                        }
                    }
                    "copy-path" => {
                        if let Some(path) = first.and_then(|t| t.path) {
                            let _ = actions::copy_text_to_clipboard(&path);
                            self.processes.push_toast(i18n::t("common.copyPath"), false);
                        }
                    }
                    "copy-pid" => {
                        if let Some(target) = first {
                            let _ = actions::copy_text_to_clipboard(&target.pid.to_string());
                            self.processes
                                .push_toast(format!("PID {}", target.pid), false);
                        }
                    }
                    "copy-cmdline" => {
                        if let Some(row) = self.processes.rows.iter().find(|r| r.key == row_key)
                            && let Some(cmd) = row
                                .primary_process()
                                .and_then(|p| p.facts.command_line.as_deref())
                        {
                            let _ = actions::copy_text_to_clipboard(cmd);
                            self.processes
                                .push_toast(i18n::t("details.section.commandLine"), false);
                        }
                    }
                    _ => {}
                }
            }
            Message::OpenEndSelected { direct } => {
                let targets = self.processes.selected_targets();
                if targets.is_empty() {
                    return;
                }
                if direct {
                    self.run_bg_action(cx, move || {
                        actions::end_processes(&targets).map(|n| format!("Ended {n}"))
                    });
                } else {
                    self.processes.active_dialog = Some(ActiveDialog::End { targets });
                }
            }
            Message::CopySelected { detailed } => {
                let Some(row) = self.processes.focused_row() else {
                    return;
                };
                let text = if detailed {
                    let defs = self.processes.visible_columns(self.snapshot.as_ref());
                    defs.iter()
                        .map(|d| {
                            format!(
                                "{}: {}",
                                column_label(d.col),
                                format_cell(row, d.col, self.processes.byte_unit)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                } else {
                    row.title.clone()
                };
                if actions::copy_text_to_clipboard(&text).is_ok() {
                    self.processes.push_toast(i18n::t("common.edit.copy"), false);
                }
            }
            Message::ExportCsv => {
                let defs = self.processes.visible_columns(self.snapshot.as_ref());
                let headers: Vec<String> = defs.iter().map(|d| column_label(d.col)).collect();
                let unit = self.processes.byte_unit;
                let data_rows: Vec<Vec<String>> = self
                    .processes
                    .rows
                    .iter()
                    .map(|r| {
                        defs.iter()
                            .map(|d| format_cell(r, d.col, unit))
                            .collect()
                    })
                    .collect();
                match actions::export_csv_file(&headers, &data_rows) {
                    Ok(path) => self.processes.push_toast(
                        format!("{} ({})", i18n::t("shell.more.csvSaved"), path.display()),
                        false,
                    ),
                    Err(e) => self
                        .processes
                        .push_toast(format!("{}: {e}", i18n::t("shell.more.csvFailed")), true),
                }
            }
            Message::OpenRunTask => {
                self.processes.active_dialog = Some(ActiveDialog::Task {
                    command: String::new(),
                    admin: false,
                    all_privileges: false,
                });
            }
            Message::OpenColumnChooser => {
                self.processes.active_dialog = Some(ActiveDialog::Columns {
                    search: String::new(),
                    category: "all".into(),
                });
            }
            Message::OpenVisibilityDialog => {
                let keep_text = self
                    .processes
                    .visibility_rules
                    .keep
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let hide_text = self
                    .processes
                    .visibility_rules
                    .hide
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                self.processes.active_dialog = Some(ActiveDialog::Visibility {
                    keep_text,
                    hide_text,
                });
            }
            Message::OpenFeaturedDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Featured {
                    input: String::new(),
                });
            }
            Message::OpenInspectorForSelected => {
                if let Some(target) = self.processes.selected_targets().into_iter().next() {
                    let t_clone = target.clone();
                    self.processes.active_dialog = Some(ActiveDialog::Inspector {
                        target,
                        kind: InspectKind::Handles,
                        report: None,
                    });
                    self.spawn_inspector(t_clone, InspectKind::Handles, cx);
                }
            }
            Message::DialogClosed(result) => {
                let Some(dialog) = self.processes.active_dialog.take() else {
                    return;
                };
                match (dialog, result) {
                    (ActiveDialog::Confirm { action_key, .. }, ContentDialogResult::Primary) => {
                        if action_key == "reset-columns" {
                            self.update(Message::ResetColumns, cx);
                        }
                    }
                    (ActiveDialog::End { targets }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            actions::end_processes(&targets).map(|n| format!("Ended {n}"))
                        });
                    }
                    (ActiveDialog::EndTree { target }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            actions::end_process_tree(&target).map(|n| format!("Ended {n}"))
                        });
                    }
                    (
                        ActiveDialog::Priority {
                            targets,
                            base,
                            io,
                            mem,
                            cpu_sets,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        self.run_bg_action(cx, move || {
                            let mut errors = Vec::new();
                            if let Err(e) = actions::set_priority(&targets, base) {
                                errors.push(e);
                            }
                            if let Err(e) = actions::set_io_priority(&targets, io) {
                                errors.push(e);
                            }
                            if let Err(e) = actions::set_memory_priority(&targets, mem) {
                                errors.push(e);
                            }
                            if let Err(e) = actions::set_cpu_sets(&targets, cpu_sets) {
                                errors.push(e);
                            }
                            if errors.is_empty() {
                                Ok(i18n::t("details.priority"))
                            } else {
                                Err(errors.join("; "))
                            }
                        });
                    }
                    (ActiveDialog::Suspend { targets, suspend }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            actions::set_suspended(&targets, suspend).map(|n| {
                                if suspend {
                                    format!("Suspended {n}")
                                } else {
                                    format!("Resumed {n}")
                                }
                            })
                        });
                    }
                    (ActiveDialog::RestartExplorer { target }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            actions::restart_explorer(target.pid, target.create_time)
                                .map(|()| i18n::t("tasks.explorer.done"))
                        });
                    }
                    (ActiveDialog::Debug { target }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            actions::attach_debugger(&target)
                                .map(|()| i18n::t("processes.menu.debug"))
                        });
                    }
                    (
                        ActiveDialog::SignOut {
                            user_name,
                            session_ids,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        self.run_bg_action(cx, move || {
                            actions::sign_out_user(&user_name, &session_ids)
                                .map(|()| i18n::t("processes.user.signOut.action"))
                        });
                    }
                    (
                        ActiveDialog::Task {
                            command,
                            admin,
                            all_privileges,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        if all_privileges {
                            self.processes.active_dialog = Some(ActiveDialog::TaskDanger {
                                command,
                                admin,
                                all_privileges,
                            });
                        } else if !command.trim().is_empty() {
                            self.run_bg_action(cx, move || {
                                actions::run_new_task(command, admin, false)
                                    .map(|()| i18n::t("tasks.started"))
                            });
                        }
                    }
                    (
                        ActiveDialog::TaskDanger {
                            command,
                            admin,
                            all_privileges,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        if !command.trim().is_empty() {
                            self.run_bg_action(cx, move || {
                                actions::run_new_task(command, admin, all_privileges)
                                    .map(|()| i18n::t("tasks.started"))
                            });
                        }
                    }
                    (ActiveDialog::Columns { .. }, ContentDialogResult::Secondary) => {
                        self.update(Message::ResetColumns, cx);
                    }
                    (
                        ActiveDialog::Visibility {
                            keep_text,
                            hide_text,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        if let (Ok(keep), Ok(hide)) = (
                            visibility::normalize(&keep_text),
                            visibility::normalize(&hide_text),
                        ) {
                            self.processes.visibility_rules.keep = keep;
                            self.processes.visibility_rules.hide = hide;
                            self.rebuild_processes();
                        } else {
                            self.processes
                                .push_toast(i18n::t("processes.visibility.invalid"), true);
                        }
                    }
                    (ActiveDialog::Note { image_name, text }, ContentDialogResult::Primary) => {
                        if text.trim().is_empty() {
                            self.processes.notes.remove(&image_name);
                        } else {
                            self.processes.notes.insert(image_name, text);
                        }
                    }
                    (ActiveDialog::DeleteService { name, .. }, ContentDialogResult::Primary) => {
                        let catalog = self.service_catalog.clone();
                        self.run_bg_action(cx, move || {
                            catalog
                                .delete(&name)
                                .map(|()| format!("Deleted {name}"))
                                .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_services_load(cx);
                    }
                    (ActiveDialog::DeleteStartup { id, name }, ContentDialogResult::Primary) => {
                        self.run_bg_action(cx, move || {
                            argus_core::startup::delete(&id)
                                .map(|()| format!("Deleted {name}"))
                                .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_startup_load(cx);
                    }
                    (
                        ActiveDialog::CloseConnection {
                            local,
                            local_port,
                            remote,
                            remote_port,
                        },
                        ContentDialogResult::Primary,
                    ) => {
                        self.run_bg_action(cx, move || {
                            argus_core::connections::close_tcp(
                                &local,
                                local_port,
                                &remote,
                                remote_port,
                            )
                            .map(|()| format!("{local}:{local_port} → {remote}:{remote_port}"))
                            .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_connections_load(cx);
                    }
                    (ActiveDialog::Fonts { sans, mono }, ContentDialogResult::Primary) => {
                        if !sans.trim().is_empty() {
                            self.settings.sans_font = sans.trim().to_owned();
                        }
                        if !mono.trim().is_empty() {
                            self.settings.mono_font = mono.trim().to_owned();
                        }
                    }
                    (ActiveDialog::HardwareSupport { markdown }, ContentDialogResult::Primary) => {
                        let _ = actions::copy_text_to_clipboard(&markdown);
                        self.processes.push_toast(i18n::t("common.edit.copy"), false);
                    }
                    (ActiveDialog::HideTray, ContentDialogResult::Primary) => {
                        self.components.tray_enabled = false;
                        self.monitors.set_tray_enabled(false);
                        let _ = host_lifecycle::compact_default_heap();
                        self.processes
                            .push_toast(i18n::t("components.tray.hide.toast"), false);
                    }
                    (ActiveDialog::CloseQuit, ContentDialogResult::Primary) => {
                        self.settings.close_to_tray = true;
                        let _ = host_lifecycle::compact_default_heap();
                    }
                    (ActiveDialog::CloseQuit, ContentDialogResult::Secondary) => {
                        self.bridge.shutdown();
                        let _ = cx.close_window();
                    }
                    _ => {}
                }
            }
            Message::TaskCommandChanged(cmd) => {
                if let Some(ActiveDialog::Task { command, .. }) = &mut self.processes.active_dialog {
                    *command = cmd;
                }
            }
            Message::TaskAdminToggled => {
                if let Some(ActiveDialog::Task { admin, .. }) = &mut self.processes.active_dialog {
                    *admin = !*admin;
                }
            }
            Message::TaskAllPrivsToggled => {
                if let Some(ActiveDialog::Task { all_privileges, .. }) =
                    &mut self.processes.active_dialog
                {
                    *all_privileges = !*all_privileges;
                }
            }
            Message::ColumnSearchChanged(q) => {
                if let Some(ActiveDialog::Columns { search, .. }) =
                    &mut self.processes.active_dialog
                {
                    *search = q;
                }
            }
            Message::ColumnCategorySelected(cat) => {
                if let Some(ActiveDialog::Columns { category, .. }) =
                    &mut self.processes.active_dialog
                {
                    *category = cat;
                }
            }
            Message::ToggleColumn(key) => {
                let selected = self.processes.columns.ordered_selected();
                let currently_on = selected.contains(&key.as_str());
                self.processes.columns.set_selected(&key, !currently_on);
                self.bridge
                    .set_extra_counters(self.processes.columns.needs_extra_counters());
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::MoveColumn { key, up } => {
                let order: Vec<String> = self
                    .processes
                    .columns
                    .ordered_selected()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                if let Some(pos) = order.iter().position(|k| k == &key) {
                    if up && pos > 0 {
                        let before = order[pos - 1].clone();
                        self.processes.columns.move_before(&key, Some(&before));
                    } else if !up && pos + 1 < order.len() {
                        let before = order.get(pos + 2).map(String::as_str);
                        self.processes.columns.move_before(&key, before);
                    }
                    self.processes.revision = self.processes.revision.wrapping_add(1);
                }
            }
            Message::ResetColumns => {
                self.processes.columns = columns::Preferences::parse(&serde_json::Value::Null);
                self.processes.col_widths.clear();
                for key in columns::DEFAULTS {
                    self.processes.columns.set_selected(key, true);
                }
                self.bridge.set_extra_counters(false);
                self.processes.revision = self.processes.revision.wrapping_add(1);
            }
            Message::VisibilityKeepChanged(t) => {
                if let Some(ActiveDialog::Visibility { keep_text, .. }) =
                    &mut self.processes.active_dialog
                {
                    *keep_text = t;
                }
            }
            Message::VisibilityHideChanged(t) => {
                if let Some(ActiveDialog::Visibility { hide_text, .. }) =
                    &mut self.processes.active_dialog
                {
                    *hide_text = t;
                }
            }
            Message::FeaturedInputChanged(t) => {
                if let Some(ActiveDialog::Featured { input }) = &mut self.processes.active_dialog {
                    *input = t;
                }
            }
            Message::FeaturedAdd => {
                if let Some(ActiveDialog::Featured { input }) = &mut self.processes.active_dialog {
                    for entry in argus_view_logic::featured::entries(input) {
                        self.processes.featured.add(&entry);
                    }
                    input.clear();
                    self.rebuild_processes();
                }
            }
            Message::FeaturedRemove(name) => {
                self.processes.featured.remove(&name);
                self.rebuild_processes();
            }
            Message::NoteTextChanged(t) => {
                if let Some(ActiveDialog::Note { text, .. }) = &mut self.processes.active_dialog {
                    *text = t;
                }
            }
            Message::PriorityBaseChanged(p) => {
                if let Some(ActiveDialog::Priority { base, .. }) =
                    &mut self.processes.active_dialog
                {
                    *base = p;
                }
            }
            Message::PriorityIoChanged(p) => {
                if let Some(ActiveDialog::Priority { io, .. }) = &mut self.processes.active_dialog {
                    *io = p;
                }
            }
            Message::PriorityMemChanged(p) => {
                if let Some(ActiveDialog::Priority { mem, .. }) = &mut self.processes.active_dialog
                {
                    *mem = p;
                }
            }
            Message::PriorityCpuSetsChanged(p) => {
                if let Some(ActiveDialog::Priority { cpu_sets, .. }) =
                    &mut self.processes.active_dialog
                {
                    *cpu_sets = p;
                }
            }
            Message::InspectorKindChanged(new_kind) => {
                if let Some(ActiveDialog::Inspector {
                    target,
                    kind,
                    report,
                }) = &mut self.processes.active_dialog
                {
                    *kind = new_kind;
                    *report = None;
                    let t = target.clone();
                    self.spawn_inspector(t, new_kind, cx);
                }
            }
            Message::InspectorReportReady(rep) => {
                if let Some(ActiveDialog::Inspector { report, .. }) =
                    &mut self.processes.active_dialog
                {
                    *report = Some(rep);
                }
            }
            Message::WindowControl {
                pid,
                create_time,
                handle,
                action,
            } => {
                self.run_bg_action(cx, move || {
                    actions::control_window(pid, create_time, handle, action)
                        .map(|()| i18n::t("processes.window.label"))
                });
            }
            Message::DismissToast(id) => {
                self.processes.dismiss_toast(id);
            }
            Message::ActionFinished { message, is_error } => {
                self.processes.push_toast(message, is_error);
                self.bridge.refresh();
            }

            // Performance Page (M3)
            Message::SelectPerfDevice(dev) => {
                self.performance.selected = dev;
            }
            Message::SetPerfSubpage(sub) => {
                self.performance.subpage = sub;
            }
            Message::SetCpuMode(mode) => {
                self.performance.cpu_mode = mode;
            }
            Message::SetCoreFilter(filter) => {
                self.performance.core_filter = filter;
            }
            Message::ToggleKernelTime => {
                self.performance.show_kernel_time = !self.performance.show_kernel_time;
            }
            Message::CpuGraphMenuAction(action) => match action.as_str() {
                "overall" => self.performance.cpu_mode = CpuMode::Overall,
                "logical" => self.performance.cpu_mode = CpuMode::Logical,
                "kernel" => {
                    self.performance.show_kernel_time = !self.performance.show_kernel_time;
                }
                _ => {}
            },

            // Services, Startup, Connections Pages (M3)
            Message::RefreshServices => self.trigger_services_load(cx),
            Message::ServicesLoaded(list) => {
                self.lists.services = Rc::new(list);
                self.lists.services_loaded = true;
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
            }
            Message::SetServiceFilter(f) => {
                self.lists.service_filter = f;
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
            }
            Message::SelectService(name) => {
                self.lists.selected_service = Some(name);
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
            }
            Message::SortServices(col) => {
                if self.lists.service_sort_col == col {
                    self.lists.service_sort_desc = !self.lists.service_sort_desc;
                } else {
                    self.lists.service_sort_col = col;
                    self.lists.service_sort_desc = false;
                }
                self.lists.services_rev = self.lists.services_rev.wrapping_add(1);
            }
            Message::OpenServicesConsole => {
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", "services.msc"])
                    .spawn();
            }
            Message::ServiceMenuAction { name, action } => {
                let catalog = self.service_catalog.clone();
                match action.as_str() {
                    "start" | "stop" | "restart" => {
                        let act = match action.as_str() {
                            "start" => ServiceAction::Start,
                            "stop" => ServiceAction::Stop,
                            _ => ServiceAction::Restart,
                        };
                        let n = name.clone();
                        self.run_bg_action(cx, move || {
                            catalog
                                .control(&n, act)
                                .map(|()| n)
                                .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_services_load(cx);
                    }
                    "st-auto" | "st-delayed" | "st-manual" | "st-disabled" => {
                        let st = match action.as_str() {
                            "st-auto" => StartType::Auto,
                            "st-delayed" => StartType::AutoDelayed,
                            "st-manual" => StartType::Manual,
                            _ => StartType::Disabled,
                        };
                        let n = name.clone();
                        self.run_bg_action(cx, move || {
                            catalog
                                .set_start_type(&n, st)
                                .map(|()| n)
                                .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_services_load(cx);
                    }
                    "copy-name" => {
                        let _ = actions::copy_text_to_clipboard(&name);
                        self.processes
                            .push_toast(i18n::t("services.menu.copyName"), false);
                    }
                    "delete" => {
                        let display_name = self
                            .lists
                            .services
                            .iter()
                            .find(|s| s.name == name)
                            .map(|s| s.display_name.clone())
                            .unwrap_or_else(|| name.clone());
                        self.processes.active_dialog =
                            Some(ActiveDialog::DeleteService { name, display_name });
                    }
                    _ => {}
                }
            }

            Message::RefreshStartup => self.trigger_startup_load(cx),
            Message::StartupLoaded(list) => {
                self.lists.startup = Rc::new(list);
                self.lists.startup_loaded = true;
                self.lists.startup_rev = self.lists.startup_rev.wrapping_add(1);
            }
            Message::SetStartupFilter(f) => {
                self.lists.startup_filter = f;
                self.lists.startup_rev = self.lists.startup_rev.wrapping_add(1);
            }
            Message::StartupMenuAction { id, action } => {
                let item = self.lists.startup.iter().find(|it| it.id == id).cloned();
                match action.as_str() {
                    "enable" | "disable" => {
                        let enabled = action.as_str() == "enable";
                        let name = item.as_ref().map(|i| i.name.clone()).unwrap_or_default();
                        self.run_bg_action(cx, move || {
                            argus_core::startup::set_enabled(&id, enabled)
                                .map(|()| name)
                                .map_err(|e| format!("{e:?}"))
                        });
                        self.trigger_startup_load(cx);
                    }
                    "copy-cmd" => {
                        if let Some(it) = item {
                            let _ = actions::copy_text_to_clipboard(&it.command);
                            self.processes
                                .push_toast(i18n::t("startup.menu.copyCommand"), false);
                        }
                    }
                    "reveal" => {
                        if let Some(path) = item.and_then(|it| it.path) {
                            self.run_bg_action(cx, move || {
                                actions::reveal_in_explorer(&path).map(|()| path)
                            });
                        }
                    }
                    "delete" => {
                        let name = item.map(|i| i.name).unwrap_or_else(|| id.clone());
                        self.processes.active_dialog =
                            Some(ActiveDialog::DeleteStartup { id, name });
                    }
                    _ => {}
                }
            }

            Message::RefreshConnections => self.trigger_connections_load(cx),
            Message::ConnectionsLoaded(list) => {
                self.lists.connections = Rc::new(list);
                self.lists.connections_loaded = true;
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
            }
            Message::SetConnFilter(f) => {
                self.lists.conn_filter = f;
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
            }
            Message::SetConnView(v) => {
                self.lists.conn_view = v;
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
            }
            Message::ToggleConnHideSystem => {
                self.lists.conn_hide_system = !self.lists.conn_hide_system;
                self.lists.connections_rev = self.lists.connections_rev.wrapping_add(1);
            }
            Message::ConnMenuAction { conn, action } => match action.as_str() {
                "copy-local" => {
                    let ep = format!("{}:{}", conn.local_address, conn.local_port);
                    let _ = actions::copy_text_to_clipboard(&ep);
                    self.processes
                        .push_toast(i18n::t("connections.menu.copyLocal"), false);
                }
                "copy-remote" => {
                    if let Some(ref r) = conn.remote_address {
                        let ep = format!("{r}:{}", conn.remote_port.unwrap_or(0));
                        let _ = actions::copy_text_to_clipboard(&ep);
                        self.processes
                            .push_toast(i18n::t("connections.menu.copyRemote"), false);
                    }
                }
                "go-process" => {
                    self.active_page = Page::Processes;
                    self.search_query = conn.pid.to_string();
                    self.rebuild_processes();
                }
                "close-conn" => {
                    if let (Some(remote), Some(remote_port)) =
                        (conn.remote_address, conn.remote_port)
                    {
                        self.processes.active_dialog = Some(ActiveDialog::CloseConnection {
                            local: conn.local_address,
                            local_port: conn.local_port,
                            remote,
                            remote_port,
                        });
                    }
                }
                _ => {}
            },

            // File Lock Finder (M3)
            Message::OpenFileLockDialog => {
                self.processes.active_dialog = Some(ActiveDialog::FileLock {
                    path: String::new(),
                    checking: false,
                    report: None,
                });
            }
            Message::FileLockPathChanged(p) => {
                if let Some(ActiveDialog::FileLock { path, .. }) = &mut self.processes.active_dialog
                {
                    *path = p;
                }
            }
            Message::FileLockScan => {
                let target_path = if let Some(ActiveDialog::FileLock {
                    path,
                    checking,
                    report,
                }) = &mut self.processes.active_dialog
                {
                    if path.trim().is_empty() {
                        return;
                    }
                    *checking = true;
                    *report = None;
                    path.trim().to_owned()
                } else {
                    return;
                };
                let completion = cx.completion();
                std::thread::spawn(move || {
                    let res = argus_core::filelock::find_lockers(&[target_path])
                        .map_err(|e| format!("{e:?}"));
                    let _ = completion.complete_with(move || Message::FileLockReportReady(res));
                });
            }
            Message::FileLockReportReady(res) => {
                if let Some(ActiveDialog::FileLock {
                    checking, report, ..
                }) = &mut self.processes.active_dialog
                {
                    *checking = false;
                    *report = Some(res);
                }
            }
            Message::FileLockShowProcess(pid) => {
                self.processes.active_dialog = None;
                self.active_page = Page::Processes;
                self.search_query = pid.to_string();
                self.rebuild_processes();
            }
            Message::FileLockEndProcess {
                pid,
                create_time,
                name,
            } => {
                let target = actions::ProcessTarget {
                    pid,
                    create_time,
                    name,
                    path: None,
                };
                self.run_bg_action(cx, move || {
                    actions::end_processes(&[target]).map(|n| format!("Ended {n}"))
                });
            }

            // History & Watch (M4)
            Message::SetHistorySubView(sv) => self.history.subview = sv,
            Message::SetHistoryRange(r) => {
                self.history.range = r;
                self.history.load_persisted(self.bridge.history_dir());
            }
            Message::SetHistoryTableMode(mode) => {
                self.history.table_mode = mode;
                if mode == history_ui::HistoryTableMode::Range {
                    self.history.load_persisted(self.bridge.history_dir());
                }
            }
            Message::HistoryTableSearchChanged(q) => self.history.table_search = q,
            Message::ToggleHistoryLane(lane) => match lane.as_str() {
                "cpu" => self.history.show_cpu_lane = !self.history.show_cpu_lane,
                "mem" => self.history.show_mem_lane = !self.history.show_mem_lane,
                "disk" => self.history.show_disk_lane = !self.history.show_disk_lane,
                "net" => self.history.show_net_lane = !self.history.show_net_lane,
                "gpu" => self.history.show_gpu_lane = !self.history.show_gpu_lane,
                _ => {}
            },
            Message::HistoryZoom(factor) => {
                self.history.zoom = (self.history.zoom * factor).clamp(1.0, 16.0);
            }
            Message::HistoryPan(delta) => {
                let next = (self.history.cursor_offset as isize + delta).max(0) as usize;
                self.history.cursor_offset = next;
            }
            Message::HistoryJumpEdge(to_latest) => {
                self.history.cursor_offset = if to_latest { 0 } else { 100 };
            }
            Message::HistoryResetView => {
                self.history.zoom = 1.0;
                self.history.cursor_offset = 0;
            }
            Message::HistoryRowMenuAction { pid, name, action } => match action.as_str() {
                "watch" => {
                    self.history.start_watch(pid, name);
                    self.history.subview = history_ui::HistorySubView::Watch;
                }
                "go-process" => {
                    self.active_page = Page::Processes;
                    self.search_query = pid.to_string();
                    self.rebuild_processes();
                }
                "copy-name" => {
                    let _ = actions::copy_text_to_clipboard(&name);
                    self.processes.push_toast(i18n::t("common.copyName"), false);
                }
                _ => {}
            },
            Message::SelectWatchRun(id) => self.history.selected_watch = Some(id),
            Message::StopWatchRun(id) => self.history.stop_watch(id),
            Message::DeleteWatchRun(id) => self.history.delete_watch(id),
            Message::OpenHistoryRangeDialog => {
                self.processes.active_dialog = Some(ActiveDialog::HistoryRange {
                    from_text: String::new(),
                    to_text: String::new(),
                });
            }
            Message::HistoryRangeFromChanged(s) => {
                if let Some(ActiveDialog::HistoryRange { from_text, .. }) =
                    &mut self.processes.active_dialog
                {
                    *from_text = s;
                }
            }
            Message::HistoryRangeToChanged(s) => {
                if let Some(ActiveDialog::HistoryRange { to_text, .. }) =
                    &mut self.processes.active_dialog
                {
                    *to_text = s;
                }
            }

            // Settings, About & M4 Dialogs
            Message::SelectSettingsSection(sec) => self.settings.section = sec,
            Message::SettingsSearchChanged(q) => self.settings.search = q,
            Message::SetLocaleIndex(Some(idx)) => {
                if let Some(&loc) = argus_core::i18n::Locale::ALL.get(idx) {
                    i18n::set_locale(loc);
                    self.rebuild_processes();
                }
            }
            Message::SetLocaleIndex(None) => {}
            Message::SetThemeChoice(choice) => {
                self.settings.theme_choice = choice;
                self.theme = match choice {
                    1 => ThemeMode::Light,
                    2 => ThemeMode::Dark,
                    _ => ThemeMode::Dark,
                };
                self.rebuild_processes();
            }
            Message::SetNavSide(side) => {
                self.nav_side = side;
            }
            Message::SetVitalsMode(mode) => {
                self.settings.vitals_mode = mode;
                self.processes.show_vitals = mode != 2;
            }
            Message::AdjustUiScale(delta) => {
                self.settings.ui_scale =
                    (self.settings.ui_scale as i32 + delta).clamp(80, 150) as u32;
            }
            Message::ResetUiScale => {
                self.settings.ui_scale = 100;
            }
            Message::AdjustFontSize(delta) => {
                self.settings.font_size =
                    (self.settings.font_size as i32 + delta).clamp(11, 20) as u32;
            }
            Message::ResetFontSize => {
                self.settings.font_size = 13;
            }
            Message::ToggleSettingBool(key) => match key.as_str() {
                "autostart" => {
                    self.settings.autostart = !self.settings.autostart;
                    if !self.test_mode {
                        if let Err(e) = host_lifecycle::set_autostart(self.settings.autostart) {
                            self.processes.push_toast(e, true);
                        }
                    }
                }
                "start_hidden" => self.settings.start_hidden = !self.settings.start_hidden,
                "close_to_tray" => self.settings.close_to_tray = !self.settings.close_to_tray,
                "tray_reopen_current" => self.components.tray_reopen_default = false,
                "tray_reopen_default" => self.components.tray_reopen_default = true,
                "hotkey" => {
                    self.settings.hotkey_enabled = !self.settings.hotkey_enabled;
                    if !self.test_mode {
                        self.hotkey.set_enabled(self.settings.hotkey_enabled);
                    }
                }
                "kernel_sensors" => {
                    self.settings.kernel_sensors = !self.settings.kernel_sensors;
                }
                "animations" => {
                    self.settings.animations_enabled = !self.settings.animations_enabled;
                    self.glide_clock.borrow_mut().animate = self.settings.animations_enabled;
                }
                "history" => self.settings.history_enabled = !self.settings.history_enabled,
                "beta" => {
                    self.settings.update_channel_beta = !self.settings.update_channel_beta;
                }
                _ => {}
            },
            Message::CopyDiagnosticInfo => {
                let diag = format!(
                    "Argus v{} ({})\nLocale: {}\nPrivileges: {}\nScale: {}% · Font: {}px",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::ARCH,
                    i18n::current_locale().tag(),
                    if self.is_elevated { "Administrator" } else { "Standard" },
                    self.settings.ui_scale,
                    self.settings.font_size,
                );
                let _ = actions::copy_text_to_clipboard(&diag);
                self.processes
                    .push_toast(i18n::t("settings.about.diagnostics.copy"), false);
            }
            Message::OpenExternalUrl(url) => {
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", &url])
                    .spawn();
            }
            Message::QuitApp => {
                std::process::exit(0);
            }
            Message::ExportSettingsJson => {
                let path = std::env::temp_dir().join("argus-reactor-settings.json");
                let payload = serde_json::json!({
                    "uiScale": self.settings.ui_scale,
                    "fontSize": self.settings.font_size,
                    "sansFont": self.settings.sans_font,
                    "monoFont": self.settings.mono_font,
                    "locale": i18n::current_locale().tag(),
                });
                match std::fs::write(&path, serde_json::to_string_pretty(&payload).unwrap_or_default()) {
                    Ok(()) => self
                        .processes
                        .push_toast(format!("{}", path.display()), false),
                    Err(e) => self.processes.push_toast(e.to_string(), true),
                }
            }
            Message::ImportSettingsJson => {
                let path = std::env::temp_dir().join("argus-reactor-settings.json");
                match std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                {
                    Some(v) => {
                        if let Some(sc) = v["uiScale"].as_u64() {
                            self.settings.ui_scale = (sc as u32).clamp(80, 150);
                        }
                        if let Some(fs) = v["fontSize"].as_u64() {
                            self.settings.font_size = (fs as u32).clamp(11, 20);
                        }
                        self.processes
                            .push_toast(i18n::t("settings.transfer.import"), false);
                    }
                    None => self.processes.push_toast(path.display().to_string(), true),
                }
            }
            Message::OpenUpdateDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Update);
            }
            Message::OpenLicenseDialog => {
                self.processes.active_dialog = Some(ActiveDialog::License);
            }
            Message::OpenNoticesDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Notices);
            }
            Message::OpenShortcutsDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Shortcuts);
            }
            Message::OpenOnboardingDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Onboarding { step: 0 });
            }
            Message::OnboardingStep(s) => {
                if let Some(ActiveDialog::Onboarding { step }) = &mut self.processes.active_dialog {
                    *step = s;
                }
            }
            Message::OpenWhatsNewDialog => {
                self.processes.active_dialog = Some(ActiveDialog::WhatsNew);
            }
            Message::OpenFontsDialog => {
                self.processes.active_dialog = Some(ActiveDialog::Fonts {
                    sans: self.settings.sans_font.clone(),
                    mono: self.settings.mono_font.clone(),
                });
            }
            Message::FontsSansChanged(s) => {
                if let Some(ActiveDialog::Fonts { sans, .. }) = &mut self.processes.active_dialog {
                    *sans = s;
                }
            }
            Message::FontsMonoChanged(m) => {
                if let Some(ActiveDialog::Fonts { mono, .. }) = &mut self.processes.active_dialog {
                    *mono = m;
                }
            }
            Message::OpenPortableCleanupDialog => {
                self.processes.active_dialog = Some(ActiveDialog::PortableCleanup);
            }
            Message::OpenHardwareSupportDialog => {
                let md = if let Some(snap) = &self.snapshot {
                    format!(
                        "# Argus Hardware Support\n- CPU: {}\n- Logical CPUs: {}\n- Disks: {}\n- NICs: {}\n- GPUs: {}\n- NPUs: {}\n- Batteries: {}",
                        snap.hardware.cpu.name,
                        snap.system.logical_cpus,
                        snap.hardware.disks.len(),
                        snap.hardware.nics.len(),
                        snap.hardware.gpus.len(),
                        snap.hardware.npus.len(),
                        snap.hardware.batteries.len()
                    )
                } else {
                    i18n::t("shell.loadingProcesses")
                };
                self.processes.active_dialog = Some(ActiveDialog::HardwareSupport { markdown: md });
            }

            // Window Picker (M4)
            Message::StartWindowPicker => {
                if !window_picker::try_begin_pick() {
                    return;
                }
                let completion = cx.completion();
                std::thread::spawn(move || {
                    let res = window_picker::run_pick_session();
                    let _ = completion.complete_with(move || Message::WindowPicked(res));
                });
            }
            Message::WindowPicked(Some(picked)) => {
                let proc_name = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.processes.iter().find(|p| p.pid == picked.pid))
                    .map(|p| p.name.to_string())
                    .unwrap_or_else(|| picked.title.clone());
                self.active_page = Page::Processes;
                self.processes.show_details = true;
                self.search_query = picked.pid.to_string();
                self.rebuild_processes();
                if let Some(row) = self
                    .processes
                    .rows
                    .iter()
                    .find(|r| r.section.is_none() && r.members().any(|m| m.pid == picked.pid))
                {
                    let key = row.key.clone();
                    self.processes.selected_keys.clear();
                    self.processes.selected_keys.insert(key.clone());
                    self.processes.focused_key = Some(key);
                }
                self.processes
                    .push_toast(format!("{proc_name} (PID {})", picked.pid), false);
            }
            Message::WindowPicked(None) => {}

            // Components, Monitors & Host Lifecycle (M5)
            Message::SelectComponentSection(sec) => self.components.section = sec,
            Message::ComponentsSearchChanged(q) => self.components.search = q,
            Message::ToggleTrayIcon => {
                if self.components.tray_enabled {
                    self.processes.active_dialog = Some(ActiveDialog::HideTray);
                } else {
                    self.components.tray_enabled = true;
                    if !self.test_mode {
                        self.monitors.set_tray_enabled(true);
                    }
                }
            }
            Message::SetTrayIconStyle(Some(idx)) => {
                self.components.tray_icon_style = idx;
            }
            Message::SetTrayIconStyle(None) => {}
            Message::ToggleTrayHoverCard => {
                self.components.tray_hover_card = !self.components.tray_hover_card;
            }
            Message::SetTrayRightClickPanel(panel) => {
                self.components.tray_right_click_panel = panel;
            }
            Message::SetTrayRefreshIndex(Some(idx)) => {
                self.components.tray_refresh_index = idx;
            }
            Message::SetTrayRefreshIndex(None) => {}
            Message::ToggleQuickPanel => {
                self.components.quick_panel_open = !self.components.quick_panel_open;
                if !self.test_mode {
                    self.monitors
                        .set_quick_panel_open(self.components.quick_panel_open);
                }
            }
            Message::ToggleDesktopMonitor => {
                self.components.desktop_enabled = !self.components.desktop_enabled;
                if !self.test_mode {
                    self.monitors.set_desktop_monitor(
                        self.components.desktop_enabled,
                        self.components.desktop_topmost,
                        self.components.desktop_click_through,
                        self.components.desktop_opacity,
                    );
                }
            }
            Message::SetDeskStyle(st) => self.components.desktop_style = st,
            Message::AdjustDeskOpacity(delta) => {
                self.components.desktop_opacity =
                    (self.components.desktop_opacity as i32 + delta).clamp(40, 100) as u8;
                if self.components.desktop_enabled && !self.test_mode {
                    self.monitors.update_desktop_properties(
                        self.components.desktop_topmost,
                        self.components.desktop_click_through,
                        self.components.desktop_opacity,
                    );
                }
            }
            Message::ToggleDeskFlag(flag) => {
                match flag.as_str() {
                    "topmost" => self.components.desktop_topmost = !self.components.desktop_topmost,
                    "locked" => self.components.desktop_locked = !self.components.desktop_locked,
                    "click_through" => {
                        self.components.desktop_click_through =
                            !self.components.desktop_click_through;
                    }
                    _ => {}
                }
                if self.components.desktop_enabled && !self.test_mode {
                    self.monitors.update_desktop_properties(
                        self.components.desktop_topmost,
                        self.components.desktop_click_through,
                        self.components.desktop_opacity,
                    );
                }
            }
            Message::ToggleTaskbarMonitor => {
                self.components.taskbar_enabled = !self.components.taskbar_enabled;
                if !self.test_mode {
                    self.monitors.set_taskbar_monitor(
                        self.components.taskbar_enabled,
                        self.components.taskbar_offset_px,
                    );
                }
            }
            Message::SetTaskbarStyle(st) => self.components.taskbar_style = st,
            Message::AdjustTaskbarOffset(delta) => {
                self.components.taskbar_offset_px =
                    (self.components.taskbar_offset_px + delta).clamp(-400, 400);
                if self.components.taskbar_enabled && !self.test_mode {
                    self.monitors
                        .update_taskbar_offset(self.components.taskbar_offset_px);
                }
            }
            Message::AdjustThreshold { critical, delta } => {
                if critical {
                    self.components.critical_threshold =
                        (self.components.critical_threshold as i32 + delta).clamp(50, 100) as u8;
                } else {
                    self.components.high_threshold =
                        (self.components.high_threshold as i32 + delta).clamp(30, 95) as u8;
                }
            }
            Message::ResetThresholds => {
                self.components.high_threshold = 80;
                self.components.critical_threshold = 95;
            }
            Message::OpenCloseQuitDialog => {
                self.processes.active_dialog = Some(ActiveDialog::CloseQuit);
            }
        }
    }

    fn view(&self, _: &AppInput, cx: &mut ViewContext<Self>) -> View {
        let pal = palette(self.theme);
        cx.window_title("Argus");
        cx.window_visuals(
            WindowVisuals::new()
                .client_size(1280.0, 800.0)
                .theme(self.theme.window_theme(self.high_contrast))
                .is_always_on_top(self.always_on_top),
        );

        let brand_logo = Border::new()
            .width(20.0)
            .height(20.0)
            .corner_radius(4.0)
            .background(argb(pal.layer_strong))
            .border_brush(argb(pal.stroke_strong))
            .border_thickness(1.0)
            .padding(3.0)
            .content(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::STAR, GridLength::STAR])
                    .rows([GridLength::STAR, GridLength::STAR, GridLength::STAR])
                    .column_spacing(1.5)
                    .row_spacing(1.5)
                    .children((
                        Ellipse::new().grid_row(0).grid_column(0).fill(argb(pal.ink2)),
                        Ellipse::new().grid_row(0).grid_column(1).fill(argb(pal.accent)),
                        Ellipse::new().grid_row(0).grid_column(2).fill(argb(pal.ink2)),
                        Ellipse::new().grid_row(1).grid_column(0).fill(argb(pal.accent)),
                        Ellipse::new().grid_row(1).grid_column(1).fill(argb(pal.ink)),
                        Ellipse::new().grid_row(1).grid_column(2).fill(argb(pal.accent)),
                        Ellipse::new().grid_row(2).grid_column(0).fill(argb(pal.ink2)),
                        Ellipse::new().grid_row(2).grid_column(1).fill(argb(pal.accent)),
                        Ellipse::new().grid_row(2).grid_column(2).fill(argb(pal.ink2)),
                    )),
            );

        let search_placeholder = match self.active_page {
            Page::Services => i18n::t("services.search"),
            Page::Startup => i18n::t("startup.search"),
            Page::Network => i18n::t("connections.search"),
            _ => i18n::t("shell.search.processes"),
        };

        let more_menu = Menu::new(
            [
                MenuItem::item("run-task", i18n::t("shell.more.runTask")),
                MenuItem::item("file-lock", i18n::t("shell.more.fileLock")),
                MenuItem::item("export-csv", i18n::t("shell.more.exportCsv")),
                MenuItem::separator("m-sep1"),
                MenuItem::item("columns", i18n::t("processes.columns.choose")),
                MenuItem::item("visibility", i18n::t("processes.visibility.edit")),
                MenuItem::item("featured", i18n::t("processes.featured.title")),
                MenuItem::item("toggle-vitals", i18n::t("settings.vitals.title")),
                MenuItem::item("toggle-nav", i18n::t("settings.navigation.title")),
                MenuItem::separator("m-sep2"),
                MenuItem::item("restart-explorer", i18n::t("tasks.explorer.title")),
                MenuItem::item("quit", i18n::t("settings.about.quit")),
            ],
            cx.callback(|k: Key| Message::MoreMenuAction(k.as_str().unwrap_or("").to_owned())),
        );

        let search_center: View = if self.active_page.is_list() {
            let hint_pill: View = if self.search_query.is_empty() {
                Border::new()
                    .background(argb(pal.layer_strong))
                    .border_brush(argb(pal.stroke))
                    .border_thickness(1.0)
                    .corner_radius(4.0)
                    .padding(Thickness::new(5.0, 1.0, 5.0, 1.0))
                    .margin(Thickness::new(0.0, 0.0, 8.0, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(
                        TextBlock::new()
                            .text("Ctrl+F")
                            .font_family(MONO)
                            .font_size(10.0)
                            .foreground(argb(pal.ink3)),
                    )
                    .into()
            } else {
                Border::new().width(0.0).into()
            };
            Grid::new()
                .width(440.0)
                .height(30.0)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .children((
                    TextBox::new()
                        .element_ref(&self.search_box_ref)
                        .automation_name(search_placeholder.clone())
                        .width(440.0)
                        .height(30.0)
                        .placeholder_text(search_placeholder)
                        .corner_radius(6.0)
                        .text(self.search_query.clone())
                        .on_text_changed(
                            cx.callback(|s: Rc<str>| Message::SearchChanged(s.to_string())),
                        ),
                    hint_pill,
                ))
                .into()
        } else {
            Border::new().height(0.0).into()
        };

        let header_bar = TitleBar::new()
            .grid_row(0)
            .left_header(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .margin(Thickness::new(14.0, 0.0, 8.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        brand_logo,
                        TextBlock::new()
                            .text("Argus")
                            .font_family(SANS)
                            .font_size(13.0)
                            .foreground(argb(pal.ink))
                            .vertical_alignment(VerticalAlignment::Center),
                    )),
            )
            .content(search_center)
            .right_header(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .margin(Thickness::new(0.0, 0.0, 6.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        Button::new()
                            .element_ref(&self.initial_focus_ref)
                            .automation_name(if self.always_on_top {
                                i18n::t("shell.window.onTopOff")
                            } else {
                                i18n::t("shell.window.onTop")
                            })
                            .style(if self.always_on_top {
                                ButtonStyle::Accent
                            } else {
                                ButtonStyle::Subtle
                            })
                            .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                            .content(FontIcon::new().glyph(glyph::PIN).font_size(13.0))
                            .on_click(cx.message(Message::ToggleAlwaysOnTop)),
                        Button::new()
                            .automation_name(i18n::t("settings.theme.title"))
                            .style(ButtonStyle::Subtle)
                            .padding(Thickness::new(8.0, 4.0, 8.0, 4.0))
                            .content(FontIcon::new().glyph(glyph::THEME).font_size(13.0))
                            .on_click(cx.message(Message::ToggleTheme)),
                    )),
            );

        // Clean flat WinUI 3 SelectorBar navigation (compact Argus tabs with 2px accent underline,
        // zero browser-tab chrome, zero stale hover tooltips, SelectionItemPattern in UIA).
        let selector_items: Vec<View> = Page::ALL
            .into_iter()
            .map(|page| {
                let title = i18n::page_title(page);
                SelectorBarItem::new()
                    .text(title.clone())
                    .is_selected(self.active_page == page)
                    .automation_name(title)
                    .into()
            })
            .collect();

        let tab_bar = Border::new()
            .grid_row(1)
            .border_brush(argb(pal.stroke))
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(10.0, 0.0, 10.0, 0.0))
            .content(
                SelectorBar::new()
                    .items(selector_items)
                    .on_selection_changed(cx.callback(|sel: Option<Rc<str>>| {
                        let page = sel
                            .as_deref()
                            .and_then(|label| {
                                Page::ALL
                                    .into_iter()
                                    .find(|&p| i18n::page_title(p) == label)
                            })
                            .unwrap_or(Page::Processes);
                        Message::SelectPage(page)
                    })),
            );

        let page_view: View = match self.active_page {
            Page::Processes => processes_ui::build_processes_page(
                &self.processes,
                self.snapshot.as_ref(),
                &self.chart_invalidator,
                self.glide_clock.clone(),
                self.icon_cache.clone(),
                more_menu,
                self.nav_side,
                pal,
                cx,
            ),
            Page::Performance => performance_ui::build_performance_page(
                &self.performance,
                self.snapshot.as_ref(),
                &self.processes.timeline,
                &self.chart_invalidator,
                self.glide_clock.clone(),
                self.processes.byte_unit,
                pal,
                cx,
            ),
            Page::Services => {
                lists_ui::build_services_page(&self.lists, &self.search_query, pal, cx)
            }
            Page::Startup => lists_ui::build_startup_page(
                &self.lists,
                self.icon_cache.clone(),
                &self.search_query,
                pal,
                cx,
            ),
            Page::Network => lists_ui::build_network_page(
                &self.lists,
                self.snapshot.as_ref(),
                self.icon_cache.clone(),
                &self.search_query,
                pal,
                cx,
            ),
            Page::History => history_ui::build_history_page(
                &self.history,
                self.snapshot.as_ref(),
                &self.processes.timeline,
                &self.chart_invalidator,
                self.glide_clock.clone(),
                self.processes.byte_unit,
                pal,
                cx,
            ),
            Page::Components => components_ui::build_components_page(
                &self.components,
                self.settings.close_to_tray,
                self.snapshot.as_ref(),
                pal,
                cx,
            ),
            Page::Settings => settings_ui::build_settings_page(
                &self.settings,
                self.nav_side,
                self.is_elevated,
                pal,
                cx,
            ),
            Page::About => settings_ui::build_about_page(
                self.snapshot.as_ref(),
                self.is_elevated,
                pal,
                cx,
            ),
        };

        let body_area: View = if self.nav_side {
            let side_items: Vec<View> = Page::ALL
                .into_iter()
                .map(|page| {
                    let title = i18n::page_title(page);
                    Button::new()
                        .automation_name(title.clone())
                        .style(if self.active_page == page {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Left)
                        .padding(Thickness::new(12.0, 7.0, 12.0, 7.0))
                        .content(title)
                        .on_click(cx.message(Message::SelectPage(page)))
                        .into()
                })
                .collect();
            Grid::new()
                .grid_row(2)
                .columns([GridLength::Pixel(168.0), GridLength::STAR])
                .children((
                    Border::new()
                        .grid_column(0)
                        .background(argb(pal.layer))
                        .border_brush(argb(pal.stroke))
                        .border_thickness(Thickness::new(0.0, 0.0, 1.0, 0.0))
                        .padding(Thickness::new(6.0, 8.0, 6.0, 8.0))
                        .content(StackPanel::new().spacing(2.0).children(side_items)),
                    Border::new().grid_column(1).content(page_view),
                ))
                .into()
        } else {
            Border::new().grid_row(2).content(page_view).into()
        };

        let metrics_text = if let Some(snap) = &self.snapshot {
            let s = &snap.system;
            format!(
                "{} {}    {} {}    {} {}    {} {}    {} {}",
                i18n::t("shell.status.threads"),
                format_thousands(s.thread_count as u64),
                i18n::t("shell.status.handles"),
                format_thousands(s.handle_count as u64),
                i18n::t("shell.status.cached"),
                format_bytes(s.cached),
                i18n::t("shell.status.pagedPool"),
                format_bytes(s.kernel_paged),
                i18n::t("shell.status.uptime"),
                format_uptime(s.uptime_ms)
            )
        } else {
            i18n::t("shell.loadingProcesses")
        };

        let privilege_label = if self.is_elevated {
            i18n::t("shell.elevation.admin")
        } else {
            i18n::t("shell.elevation.standard")
        };

        let status_bar = Border::new()
            .grid_row(4)
            .height(36.0)
            .border_brush(argb(pal.stroke))
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::new(16.0, 0.0, 16.0, 0.0))
            .content(
                Grid::new()
                    .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                    .column_spacing(12.0)
                    .children((
                        StackPanel::new()
                            .grid_column(0)
                            .orientation(Orientation::Horizontal)
                            .spacing(14.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .children((
                                TextBlock::new()
                                    .text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .font_family(MONO)
                                    .font_size(11.5)
                                    .foreground(argb(pal.ink2)),
                                TextBlock::new()
                                    .text(metrics_text)
                                    .font_family(MONO)
                                    .font_size(11.0)
                                    .text_trimming(TextTrimming::CharacterEllipsis)
                                    .foreground(argb(pal.ink3)),
                            )),
                        Border::new().grid_column(1),
                        StackPanel::new()
                            .grid_column(2)
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .children((
                                Ellipse::new()
                                    .width(6.0)
                                    .height(6.0)
                                    .fill(argb(if self.paused { pal.ink3 } else { pal.cpu }))
                                    .vertical_alignment(VerticalAlignment::Center),
                                ComboBox::new()
                                    .automation_name(i18n::t("shell.interval.label"))
                                    .items_source([
                                        "Updates every 0.5 s",
                                        "Updates every 1 s",
                                        "Updates every 2 s",
                                        "Updates every 5 s",
                                    ])
                                    .selected_index(Some(self.refresh_index))
                                    .on_selection_changed(cx.callback(Message::SetRefreshIndex)),
                                Button::new()
                                    .automation_name(if self.paused {
                                        i18n::t("shell.resume")
                                    } else {
                                        i18n::t("shell.pause")
                                    })
                                    .style(ButtonStyle::Subtle)
                                    .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                    .content(
                                        FontIcon::new()
                                            .glyph(if self.paused {
                                                glyph::PLAY
                                            } else {
                                                glyph::PAUSE
                                            })
                                            .font_size(11.0),
                                    )
                                    .on_click(cx.message(Message::TogglePause)),
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(5.0)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .children((
                                        FontIcon::new()
                                            .glyph(glyph::SHIELD)
                                            .font_size(11.0)
                                            .foreground(argb(if self.is_elevated {
                                                pal.accent
                                            } else {
                                                pal.ink3
                                            })),
                                        TextBlock::new()
                                            .text(privilege_label)
                                            .font_family(SANS)
                                            .font_size(11.0)
                                            .foreground(argb(pal.ink2)),
                                    )),
                            )),
                    )),
            );

        let toast_overlay = Border::new()
            .grid_row(3)
            .content(dialogs::build_toast_overlay(&self.processes, pal, cx));

        let key_sender = cx.sender();
        let active_page = self.active_page;
        let has_dialog = self.processes.active_dialog.is_some();
        let nav_bar_view: View = if self.nav_side {
            Border::new().grid_row(1).height(0.0).into()
        } else {
            tab_bar.into()
        };
        let glide_active = !self.paused
            && self.settings.animations_enabled
            && !self.hidden_test_mode
            && matches!(
                self.active_page,
                Page::Performance | Page::History
            )
            || (!self.paused
                && self.settings.animations_enabled
                && !self.hidden_test_mode
                && self.active_page == Page::Processes
                && self.processes.show_vitals);

        let root_grid = Grid::new()
            .rows([
                GridLength::Auto,
                GridLength::Auto,
                GridLength::STAR,
                GridLength::Auto,
                GridLength::Auto,
            ])
            .children((
                header_bar,
                nav_bar_view,
                body_area,
                toast_overlay,
                status_bar,
                component::<GlideDriver>(
                    "glide-driver",
                    GlideInput {
                        invalidator: self.chart_invalidator.clone(),
                        active: glide_active,
                    },
                ),
            ));

        let mut root = Border::new()
            .on_preview_key_down(RoutedCallback::new(move |info: KeyEventInfo| {
                if let Some(msg) = map_shortcut(info, active_page, has_dialog) {
                    let _ = key_sender.send(msg);
                    true
                } else {
                    false
                }
            }))
            .content(root_grid);
        if !self.high_contrast {
            root = root.background(argb(pal.window_bg));
        }

        let root_view: View = root.into();
        if let Some(dialog) = dialogs::build_active_dialog(&self.processes, pal, cx) {
            root_view.content_dialog(dialog)
        } else {
            root_view
        }
    }
}

/// Reads the current cursor screen X and main window DPI for smooth 60fps column drag-resizing.
fn current_cursor_x_and_dpi() -> (i32, f64) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetCursorPos};
    use windows::core::w;

    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let dpi = unsafe {
        FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("Argus"))
            .ok()
            .map(|h| GetDpiForWindow(h).max(96) as f64)
            .unwrap_or(96.0)
    };
    (pt.x, dpi)
}

/// Non-interactive smoke test verifying all i18n keys, theme tokens, and live `argus-app` snapshot delivery.
fn run_smoke_test() -> Result<(), String> {
    let dark = palette(ThemeMode::Dark);
    let light = palette(ThemeMode::Light);
    if dark.window_bg == light.window_bg {
        return Err("Dark and Light palettes must differ".into());
    }
    let verified_keys = i18n::verify_all_keys()?;
    if verified_keys == 0 {
        return Err("No i18n keys verified".into());
    }
    let bridge = SamplerBridge::start(
        Duration::from_millis(500),
        "dev.argus.taskmanager.test.smoke",
        false,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some(snap) = bridge.latest()
            && !snap.processes.is_empty()
        {
            bridge.shutdown();
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bridge.shutdown();
    Err("Timed out waiting for live argus-app Snapshot".into())
}

/// Runs headless with the live `argus-app` sampler when `--hidden` is supplied, never creating
/// or activating a foreground window.
fn run_hidden(identifier: &str, stop_after_ms: Option<u64>) {
    let bridge = SamplerBridge::start(Duration::from_millis(1000), identifier, false);
    if let Some(ms) = stop_after_ms {
        std::thread::sleep(Duration::from_millis(ms));
    } else {
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    bridge.shutdown();
}

fn main() {
    i18n::init();
    regional::init();
    let options = Options::parse();
    cli::apply_process_identifier(&options.identifier);
    let instance_guard = SingleInstanceGuard::acquire(&options.identifier);
    if !options.test && !options.smoke_test && instance_guard.already_running {
        let _ = host_lifecycle::activate_existing_argus_window();
        return;
    }

    if options.smoke_test {
        if let Err(err) = run_smoke_test() {
            eprintln!("SMOKE_TEST_FAILED: {err}");
            std::process::exit(1);
        }
        std::process::exit(0);
    }

    // Standalone `--hidden` (without `--test`) stays headless in the background.
    // `--hidden --test` runs the real WinUI render loop and hides the created HWND via `SW_HIDE`
    // so automated Gate 4 benchmarks (`FindMainWindowForPid` + `ShowBottomNoActivate`) measure
    // the genuine rendered UI rather than an empty headless process.
    if options.hidden && !options.test {
        run_hidden(&options.identifier, options.stop_after_ms);
        return;
    }

    let prior_foreground = if options.test {
        cli::capture_foreground_window()
    } else {
        0
    };

    // Start the argus-app SamplerBridge immediately in parallel with WinUI Application::Start
    // so the initial process snapshot overlaps with XAML bootstrap (~250-300 ms faster TTPL).
    let early = SamplerBridge::start(
        Duration::from_millis(INTERVALS_MS[1]),
        &options.identifier,
        !options.test,
    );
    if let Ok(mut slot) = EARLY_BRIDGE.lock() {
        *slot = Some(early);
    }

    let input = AppInput {
        initial_page: options.page.unwrap_or(Page::Processes),
        identifier: options.identifier,
        test_mode: options.test,
        hidden_test_mode: options.hidden && options.test,
        prior_foreground,
        stop_after_ms: options.stop_after_ms,
    };

    App::run_component::<ArgusReactorApp>(input).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_info(vk: u32, modifiers: InputModifiers) -> KeyEventInfo {
        KeyEventInfo {
            key: VirtualKey(vk),
            original_key: VirtualKey(vk),
            status: PhysicalKeyStatus::default(),
            modifiers,
        }
    }

    #[test]
    fn maps_ctrl_navigation_and_table_shortcuts() {
        let ctrl = InputModifiers::CONTROL;
        let mut ctrl_shift = InputModifiers::CONTROL;
        ctrl_shift |= InputModifiers::SHIFT;

        assert!(matches!(
            map_shortcut(key_info(0x09, ctrl), Page::Processes, false),
            Some(Message::CyclePage(false))
        ));
        assert!(matches!(
            map_shortcut(key_info(0x09, ctrl_shift), Page::Processes, false),
            Some(Message::CyclePage(true))
        ));
        assert!(matches!(
            map_shortcut(key_info(0x46, ctrl), Page::Processes, false),
            Some(Message::FocusSearch)
        ));
        assert!(matches!(
            map_shortcut(key_info(0x4E, ctrl), Page::Processes, false),
            Some(Message::OpenRunTask)
        ));
        assert!(matches!(
            map_shortcut(key_info(0x2E, InputModifiers::NONE), Page::Processes, false),
            Some(Message::OpenEndSelected { direct: false })
        ));
        assert!(matches!(
            map_shortcut(key_info(0x2E, InputModifiers::SHIFT), Page::Processes, false),
            Some(Message::OpenEndSelected { direct: true })
        ));
        assert!(matches!(
            map_shortcut(key_info(0x74, InputModifiers::NONE), Page::Processes, false),
            Some(Message::RefreshNow)
        ));
        for (i, expected) in Page::ALL.into_iter().enumerate() {
            let msg = map_shortcut(key_info(0x31 + i as u32, ctrl), Page::Processes, false);
            assert!(
                matches!(msg, Some(Message::SelectPage(p)) if p == expected),
                "Ctrl+{} should select {:?}",
                i + 1,
                expected
            );
        }
    }
}
