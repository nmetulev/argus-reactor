//! Strongly typed application message bus shared across `main`, `processes_ui`, and `dialogs`.

use argus_core::actions::Priority;
use argus_core::app_windows::WindowAction;
use argus_core::connections::Connection;
use argus_core::filelock::LockReport;
use argus_core::inspector::{Kind as InspectKind, Report as InspectReport};
use argus_core::process::{CpuSets, IoPriority, MemoryPriority};
use argus_core::services::ServiceInfo;
use argus_core::startup::StartupItem;
use argus_view_logic::columns::ProcessColumn;
use argus_view_logic::page::Page;
use argus_view_logic::views::{ConnectionView, CpuMode, DevicePage, ProcessView, TreemapMode};
use windows_reactor::ContentDialogResult;

use crate::components_ui::{ComponentSection, DeskStyle, TaskbarStyle};
use crate::history_ui::{HistoryRange, HistorySubView, HistoryTableMode};
use crate::lists_ui::{ConnFilter, ServiceFilter, ServiceSortCol, StartupFilter};
use crate::performance_ui::{CoreFilter, PerfDevice};
use crate::settings_ui::SettingsSection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeTable {
    Processes,
    Services,
    Startup,
    Network,
    History,
}

#[derive(Clone, Debug)]
pub enum Message {
    PollSnapshot,
    DemoteTestWindow,
    StopAfterElapsed,
    RefreshNow,

    // Navigation & Chrome
    SelectPage(Page),
    CyclePage(bool),
    ToggleNavLayout,
    FocusSearch,
    SearchChanged(String),
    ToggleTheme,
    ToggleAlwaysOnTop,
    TogglePause,
    SetRefreshIndex(Option<usize>),
    MoreMenuAction(String),

    // Processes View Modes & Filters
    SetProcessView(ProcessView),
    SetTreemapMode(TreemapMode),
    SortBy(ProcessColumn),
    ToggleExpand(String),
    ExpandAll,
    CollapseAll,
    ToggleFeaturedOnly,
    ToggleHideSystem,
    ToggleVitals,
    ToggleDetails,
    AdjustDetailsWidth(f64),
    BeginColResize {
        table: ResizeTable,
        key: String,
        start_width: f64,
        min_w: f64,
        max_w: f64,
    },
    PollColResize,

    // Selection & Keyboard Navigation
    SelectRow { key: String, ctrl: bool, shift: bool },
    SelectAllRows,
    MoveSelection { delta: isize, extend: bool },
    JumpSelection { to_end: bool, extend: bool },
    ExpandOrCollapseFocused(bool),
    ClearSelectionOrDialog,

    // Context Menus & Process Actions
    RowMenuAction { row_key: String, action: String },
    HeaderMenuAction { col: ProcessColumn, action: String },
    OpenEndSelected { direct: bool },
    CopySelected { detailed: bool },
    ExportCsv,

    // Dialogs & Toasts
    OpenRunTask,
    OpenColumnChooser,
    OpenVisibilityDialog,
    OpenFeaturedDialog,
    OpenInspectorForSelected,
    DialogClosed(ContentDialogResult),
    TaskCommandChanged(String),
    TaskAdminToggled,
    TaskAllPrivsToggled,
    ColumnSearchChanged(String),
    ColumnCategorySelected(String),
    ToggleColumn(String),
    MoveColumn { key: String, up: bool },
    ResetColumns,
    VisibilityKeepChanged(String),
    VisibilityHideChanged(String),
    FeaturedInputChanged(String),
    FeaturedAdd,
    FeaturedRemove(String),
    NoteTextChanged(String),
    PriorityBaseChanged(Priority),
    PriorityIoChanged(IoPriority),
    PriorityMemChanged(MemoryPriority),
    PriorityCpuSetsChanged(CpuSets),
    InspectorKindChanged(InspectKind),
    InspectorReportReady(InspectReport),
    WindowControl { pid: u32, create_time: argus_core::identity::ProcessBirthMs, handle: Option<isize>, action: WindowAction },
    DismissToast(u64),
    ActionFinished { message: String, is_error: bool },

    // Performance Page (M3)
    SelectPerfDevice(PerfDevice),
    SetPerfSubpage(DevicePage),
    SetCpuMode(CpuMode),
    SetCoreFilter(CoreFilter),
    ToggleKernelTime,
    CpuGraphMenuAction(String),

    // Services, Startup, Connections Pages (M3)
    RefreshServices,
    ServicesLoaded(Vec<ServiceInfo>),
    SetServiceFilter(ServiceFilter),
    SelectService(String),
    SortServices(ServiceSortCol),
    OpenServicesConsole,
    ServiceMenuAction { name: String, action: String },

    RefreshStartup,
    StartupLoaded(Vec<StartupItem>),
    SetStartupFilter(StartupFilter),
    StartupMenuAction { id: String, action: String },

    RefreshConnections,
    ConnectionsLoaded(Vec<Connection>),
    SetConnFilter(ConnFilter),
    SetConnView(ConnectionView),
    ToggleConnHideSystem,
    ConnMenuAction { conn: Connection, action: String },

    // File Lock Finder (M3)
    OpenFileLockDialog,
    FileLockPathChanged(String),
    FileLockScan,
    FileLockReportReady(Result<LockReport, String>),
    FileLockShowProcess(u32),
    FileLockEndProcess { pid: u32, create_time: argus_core::identity::ProcessBirthMs, name: String },

    // History & Watch (M4)
    SetHistorySubView(HistorySubView),
    SetHistoryRange(HistoryRange),
    SetHistoryTableMode(HistoryTableMode),
    HistoryTableSearchChanged(String),
    ToggleHistoryLane(String),
    HistoryZoom(f64),
    HistoryPan(isize),
    HistoryJumpEdge(bool),
    HistoryResetView,
    HistoryRowMenuAction { pid: u32, name: String, action: String },
    SelectWatchRun(u64),
    StopWatchRun(u64),
    DeleteWatchRun(u64),
    OpenHistoryRangeDialog,
    HistoryRangeFromChanged(String),
    HistoryRangeToChanged(String),

    // Settings, About & M4 Dialogs
    SelectSettingsSection(SettingsSection),
    SettingsSearchChanged(String),
    SetLocaleIndex(Option<usize>),
    SetThemeChoice(u8),
    SetNavSide(bool),
    SetVitalsMode(u8),
    AdjustUiScale(i32),
    ResetUiScale,
    AdjustFontSize(i32),
    ResetFontSize,
    ToggleSettingBool(String),
    ExportSettingsJson,
    ImportSettingsJson,
    CopyDiagnosticInfo,
    OpenExternalUrl(String),
    QuitApp,
    OpenUpdateDialog,
    OpenLicenseDialog,
    OpenNoticesDialog,
    OpenShortcutsDialog,
    OpenOnboardingDialog,
    OnboardingStep(usize),
    OpenWhatsNewDialog,
    OpenFontsDialog,
    FontsSansChanged(String),
    FontsMonoChanged(String),
    OpenPortableCleanupDialog,
    OpenHardwareSupportDialog,

    // Window Picker (M4)
    StartWindowPicker,
    WindowPicked(Option<crate::window_picker::PickResult>),

    // Components, Monitors & Host Lifecycle (M5)
    SelectComponentSection(ComponentSection),
    ComponentsSearchChanged(String),
    ToggleTrayIcon,
    SetTrayIconStyle(Option<usize>),
    ToggleTrayHoverCard,
    SetTrayRightClickPanel(bool),
    SetTrayRefreshIndex(Option<usize>),
    ToggleQuickPanel,
    ToggleDesktopMonitor,
    SetDeskStyle(DeskStyle),
    AdjustDeskOpacity(i32),
    ToggleDeskFlag(String),
    ToggleTaskbarMonitor,
    SetTaskbarStyle(TaskbarStyle),
    AdjustTaskbarOffset(i32),
    AdjustThreshold { critical: bool, delta: i32 },
    ResetThresholds,
    OpenCloseQuitDialog,
}
