//! Processes page state powered 100% by `argus-view-logic` (`process_rows`, all 78
//! `ProcessColumn`s, `ProcessView`, `TreemapMode`, `Featured`, `visibility::Rules`, `Timeline`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_core::actions::Priority;
use argus_core::inspector::{Kind as InspectKind, Report as InspectReport};
use argus_core::process::{CpuSets, IoPriority, MemoryPriority};
use argus_view_logic::columns::{self, Definition, Format, ProcessColumn, Sources};
use argus_view_logic::featured::Featured;
use argus_view_logic::model::{self, ProcessOptions, Row, RowKind, Timeline};
use argus_view_logic::units::{ByteUnit, ByteUnitExt};
use argus_view_logic::views::{ProcessView, TreemapMode};
use argus_view_logic::visibility::Rules as VisibilityRules;

use crate::actions::ProcessTarget;
use crate::i18n;

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum ActiveDialog {
    Confirm {
        title: String,
        body: String,
        action_key: String,
    },
    End {
        targets: Vec<ProcessTarget>,
    },
    EndTree {
        target: ProcessTarget,
    },
    Priority {
        targets: Vec<ProcessTarget>,
        base: Priority,
        io: IoPriority,
        mem: MemoryPriority,
        cpu_sets: CpuSets,
    },
    Suspend {
        targets: Vec<ProcessTarget>,
        suspend: bool,
    },
    RestartExplorer {
        target: ProcessTarget,
    },
    Debug {
        target: ProcessTarget,
    },
    SignOut {
        user_name: String,
        session_ids: Vec<u32>,
    },
    Task {
        command: String,
        admin: bool,
        all_privileges: bool,
    },
    TaskDanger {
        command: String,
        admin: bool,
        all_privileges: bool,
    },
    Inspector {
        target: ProcessTarget,
        kind: InspectKind,
        report: Option<InspectReport>,
    },
    Columns {
        search: String,
        category: String,
    },
    Visibility {
        keep_text: String,
        hide_text: String,
    },
    Featured {
        input: String,
    },
    Note {
        image_name: String,
        text: String,
    },
    DeleteService {
        name: String,
        display_name: String,
    },
    DeleteStartup {
        id: String,
        name: String,
    },
    CloseConnection {
        local: String,
        local_port: u16,
        remote: String,
        remote_port: u16,
    },
    FileLock {
        path: String,
        checking: bool,
        report: Option<Result<argus_core::filelock::LockReport, String>>,
    },
    Update,
    License,
    Notices,
    Shortcuts,
    HistoryRange {
        from_text: String,
        to_text: String,
    },
    Onboarding {
        step: usize,
    },
    WhatsNew,
    Fonts {
        sans: String,
        mono: String,
    },
    PortableCleanup,
    HardwareSupport {
        markdown: String,
    },
    HideTray,
    CloseQuit,
}

pub struct ProcessesState {
    pub view_mode: ProcessView,
    pub treemap_mode: TreemapMode,
    pub sort_col: ProcessColumn,
    pub sort_desc: bool,
    pub columns: columns::Preferences,
    pub col_widths: HashMap<String, f64>,
    pub byte_unit: ByteUnit,
    pub expanded: HashSet<String>,
    pub tree_expanded: HashSet<String>,
    pub sections: HashSet<String>,
    pub user_folds: HashSet<String>,
    pub hosted: HashMap<u64, Vec<String>>,
    pub hide_system: bool,
    pub visibility_rules: VisibilityRules,
    pub featured_only: bool,
    pub featured: Featured,
    pub notes: HashMap<String, String>,
    pub show_vitals: bool,
    pub show_details: bool,
    pub details_width: f64,
    pub selected_keys: HashSet<String>,
    pub focused_key: Option<String>,
    pub anchor_key: Option<String>,
    pub rows: Rc<Vec<Row>>,
    pub revision: u64,
    pub timeline: Timeline,
    pub active_dialog: Option<ActiveDialog>,
    pub toasts: Vec<Toast>,
    pub next_toast_id: u64,
}

impl Default for ProcessesState {
    fn default() -> Self {
        let mut columns = columns::Preferences::parse(&serde_json::Value::Null);
        // Ensure default columns are populated cleanly.
        if columns.ordered_selected().is_empty() {
            for key in columns::DEFAULTS {
                columns.set_selected(key, true);
            }
        }
        Self {
            view_mode: ProcessView::Apps,
            treemap_mode: TreemapMode::Cpu,
            sort_col: ProcessColumn::Cpu,
            sort_desc: true,
            columns,
            col_widths: HashMap::new(),
            byte_unit: ByteUnit::Traditional,
            expanded: HashSet::new(),
            tree_expanded: HashSet::new(),
            sections: HashSet::new(),
            user_folds: HashSet::new(),
            hosted: HashMap::new(),
            hide_system: false,
            visibility_rules: VisibilityRules::default(),
            featured_only: false,
            featured: Featured::default(),
            notes: HashMap::new(),
            show_vitals: true,
            show_details: false,
            details_width: 300.0,
            selected_keys: HashSet::new(),
            focused_key: None,
            anchor_key: None,
            rows: Rc::new(Vec::new()),
            revision: 1,
            timeline: Timeline::new(),
            active_dialog: None,
            toasts: Vec::new(),
            next_toast_id: 1,
        }
    }
}

impl ProcessesState {
    pub fn push_toast(&mut self, message: impl Into<String>, is_error: bool) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        self.toasts.push(Toast {
            id,
            message: message.into(),
            is_error,
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    pub fn visible_columns(&self, snapshot: Option<&Arc<Snapshot>>) -> Vec<&'static Definition> {
        let sources = snapshot.map_or(Sources::ALL, |s| Sources::of(s));
        let mut defs = self.columns.visible(sources);
        if defs.is_empty() {
            defs.push(ProcessColumn::Name.definition());
        }
        defs
    }

    pub fn rebuild_rows(&mut self, snapshot: &Arc<Snapshot>, query: &str) {
        let options = ProcessOptions {
            mode: self.view_mode,
            query,
            sort: self.sort_col,
            descending: self.sort_desc,
            expanded: &self.expanded,
            tree_expanded: &self.tree_expanded,
            sections: &self.sections,
            hosted: &self.hosted,
            visibility: self.hide_system.then_some(&self.visibility_rules),
            featured: self.featured_only.then_some(&self.featured),
            users: None,
            user_folds: &self.user_folds,
            open: false,
        };
        let built = model::process_rows(snapshot, options);
        self.rows = Rc::new(built);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn toggle_expand(&mut self, key: &str) {
        let set = if self.view_mode == ProcessView::Tree {
            &mut self.tree_expanded
        } else if key.starts_with("section:") {
            &mut self.sections
        } else {
            &mut self.expanded
        };
        if !set.remove(key) {
            set.insert(key.to_owned());
        }
    }

    pub fn expand_all(&mut self, snapshot: &Arc<Snapshot>) {
        self.sections.clear();
        if self.view_mode == ProcessView::Tree {
            self.tree_expanded = model::tree_parents(&snapshot.processes);
        } else {
            for row in self.rows.iter() {
                if matches!(row.kind, RowKind::ProcessGroup { .. }) {
                    self.expanded.insert(row.key.clone());
                }
            }
        }
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.tree_expanded.clear();
    }

    pub fn select_row(&mut self, key: &str, ctrl: bool, shift: bool) {
        if shift {
            if let Some(anchor) = self.anchor_key.clone()
                && let (Some(a), Some(b)) = (
                    self.rows.iter().position(|r| r.key == anchor),
                    self.rows.iter().position(|r| r.key == key),
                )
            {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                self.selected_keys.clear();
                for row in &self.rows[lo..=hi] {
                    if row.section.is_none() {
                        self.selected_keys.insert(row.key.clone());
                    }
                }
                self.focused_key = Some(key.to_owned());
                return;
            }
        }
        if ctrl {
            if !self.selected_keys.remove(key) {
                self.selected_keys.insert(key.to_owned());
            }
            self.focused_key = Some(key.to_owned());
            self.anchor_key = Some(key.to_owned());
        } else {
            self.selected_keys.clear();
            self.selected_keys.insert(key.to_owned());
            self.focused_key = Some(key.to_owned());
            self.anchor_key = Some(key.to_owned());
        }
    }

    pub fn select_all(&mut self) {
        self.selected_keys.clear();
        for row in self.rows.iter() {
            if row.section.is_none() {
                self.selected_keys.insert(row.key.clone());
            }
        }
    }

    pub fn move_selection(&mut self, delta: isize, extend: bool) {
        let selectable: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.section.is_none())
            .map(|(i, _)| i)
            .collect();
        if selectable.is_empty() {
            return;
        }
        let current_pos = self
            .focused_key
            .as_deref()
            .and_then(|k| selectable.iter().position(|&idx| self.rows[idx].key == k));
        let next_pos = match current_pos {
            Some(pos) => (pos as isize + delta).clamp(0, selectable.len() as isize - 1) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    selectable.len() - 1
                }
            }
        };
        let next_key = self.rows[selectable[next_pos]].key.clone();
        self.select_row(&next_key, false, extend);
    }

    pub fn jump_selection(&mut self, to_end: bool, extend: bool) {
        let target = if to_end {
            self.rows.iter().rev().find(|r| r.section.is_none())
        } else {
            self.rows.iter().find(|r| r.section.is_none())
        };
        if let Some(row) = target {
            let key = row.key.clone();
            self.select_row(&key, false, extend);
        }
    }

    pub fn selected_targets(&self) -> Vec<ProcessTarget> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for row in self.rows.iter() {
            if !self.selected_keys.contains(&row.key) {
                continue;
            }
            for p in row.members() {
                if seen.insert((p.pid, p.create_time.0)) {
                    out.push(ProcessTarget {
                        pid: p.pid,
                        create_time: p.create_time,
                        name: p.name.to_string(),
                        path: p.path.as_deref().map(str::to_owned),
                    });
                }
            }
        }
        out
    }

    pub fn focused_row(&self) -> Option<&Row> {
        self.focused_key
            .as_deref()
            .and_then(|k| self.rows.iter().find(|r| r.key == k))
            .or_else(|| {
                self.selected_keys
                    .iter()
                    .next()
                    .and_then(|k| self.rows.iter().find(|r| r.key == *k))
            })
    }

    pub fn targets_for_row(&self, key: &str) -> Vec<ProcessTarget> {
        if self.selected_keys.contains(key) && self.selected_keys.len() > 1 {
            return self.selected_targets();
        }
        let Some(row) = self.rows.iter().find(|r| r.key == key) else {
            return Vec::new();
        };
        row.members()
            .map(|p| ProcessTarget {
                pid: p.pid,
                create_time: p.create_time,
                name: p.name.to_string(),
                path: p.path.as_deref().map(str::to_owned),
            })
            .collect()
    }
}

/// Formats any of the 78 `ProcessColumn`s for a `Row` using `argus_view_logic::columns` and
/// regional number/byte-unit formatting.
pub fn format_cell(row: &Row, col: ProcessColumn, unit: ByteUnit) -> String {
    if col == ProcessColumn::Name {
        return row.title.clone();
    }
    if row.section.is_some() {
        return String::new();
    }
    match col.format() {
        Format::Name | Format::Text => {
            if let Some(raw) = row.column_text(col) {
                col.shown(raw).into_owned()
            } else {
                String::new()
            }
        }
        Format::Identifier => row
            .metric(col)
            .map(|v| format!("{}", v as u64))
            .unwrap_or_default(),
        Format::Count => row
            .metric(col)
            .map(|v| format!("{}", v as u64))
            .unwrap_or_default(),
        Format::Percent => row
            .metric(col)
            .map(|v| argus_view_logic::regional::numeric(format!("{v:.1}%")))
            .unwrap_or_else(|| "—".into()),
        Format::Memory | Format::AddressSpace => row
            .metric(col)
            .map(|v| unit.memory(v))
            .unwrap_or_else(|| "—".into()),
        Format::Rate | Format::Network => row
            .metric(col)
            .map(|v| {
                if v < 0.5 {
                    "—".into()
                } else {
                    unit.rate(v)
                }
            })
            .unwrap_or_else(|| "—".into()),
        Format::EventRate => row
            .metric(col)
            .map(|v| format!("{}/s", v.round() as u64))
            .unwrap_or_else(|| "—".into()),
        Format::Duration => row
            .metric(col)
            .map(|ms| format_duration_ms(ms as u64))
            .unwrap_or_else(|| "—".into()),
        Format::Timestamp => row
            .metric(col)
            .map(|ms| format_timestamp_ms(ms as i64))
            .unwrap_or_else(|| "—".into()),
        Format::Boolean => row
            .metric(col)
            .map(|v| {
                if v >= 0.5 {
                    i18n::t("common.on")
                } else {
                    String::new()
                }
            })
            .unwrap_or_default(),
        Format::Power => row
            .metric(col)
            .map(columns::power_label)
            .unwrap_or_else(|| "—".into()),
    }
}

/// Returns the localized column header label from `locales/*/processes.json`.
pub fn column_label(col: ProcessColumn) -> String {
    i18n::t(&format!("processes.column.{}.label", col.key()))
}

fn format_duration_ms(ms: u64) -> String {
    let secs = ms / 1000;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h}:{m:02}:{s:02}")
}

fn format_timestamp_ms(ms: i64) -> String {
    if ms <= 0 {
        return "—".into();
    }
    let Ok(dt) = time::OffsetDateTime::from_unix_timestamp_nanos((ms as i128) * 1_000_000) else {
        return "—".into();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month() as u8,
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_78_process_column_labels_resolve_in_locales() {
        i18n::init();
        assert_eq!(columns::DEFINITIONS.len(), 78);
        for def in columns::DEFINITIONS {
            let text = column_label(def.col);
            assert!(
                !text.is_empty() && !text.starts_with("processes.column."),
                "missing label for column {}",
                def.key
            );
        }
    }
}
