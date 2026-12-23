//! All Milestone 2 `ContentDialog` modals (`Confirm`, `End`, `EndTree`, `Priority`, `Suspend`,
//! `RestartExplorer`, `Debug`, `SignOut`, `Task`, `TaskDanger`, `Inspector`, `Columns`,
//! `Visibility`, `Featured`, `Note`) plus the Toast notification overlay (`InfoBar`).

use std::rc::Rc;

use argus_core::actions::Priority;
use argus_core::inspector::{Entry as InspectEntry, Kind as InspectKind};
use argus_core::process::{CpuSets, IoPriority, MemoryPriority};
use argus_view_logic::columns;
use windows_reactor::*;

use crate::i18n;
use crate::message::Message;
use crate::processes_state::{ActiveDialog, ProcessesState, column_label};
use crate::theme::{Palette, argb};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

pub fn build_toast_overlay<C: Component<Message = Message>>(
    state: &ProcessesState,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    if state.toasts.is_empty() {
        return Border::new().height(0.0).into();
    }
    let items: Vec<View> = state
        .toasts
        .iter()
        .map(|toast| {
            let tid = toast.id;
            Border::new()
                .background(argb(if toast.is_error {
                    pal.danger
                } else {
                    pal.flyout
                }))
                .border_brush(argb(pal.stroke_strong))
                .border_thickness(1.0)
                .corner_radius(6.0)
                .padding(Thickness::new(12.0, 6.0, 8.0, 6.0))
                .content(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .column_spacing(8.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(toast.message.clone())
                                .font_family(SANS)
                                .font_size(12.0)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(if toast.is_error {
                                    pal.on_danger
                                } else {
                                    pal.ink
                                }))
                                .vertical_alignment(VerticalAlignment::Center),
                            Button::new()
                                .grid_column(1)
                                .automation_name(i18n::t("common.close"))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .content(FontIcon::new().glyph("\u{E711}").font_size(10.0))
                                .on_click(cx.message(Message::DismissToast(tid))),
                        )),
                )
                .into()
        })
        .collect();

    StackPanel::new()
        .spacing(6.0)
        .margin(Thickness::new(16.0, 8.0, 16.0, 8.0))
        .children(items)
        .into()
}

pub fn build_active_dialog<C: Component<Message = Message>>(
    state: &ProcessesState,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> Option<ContentDialog> {
    let dialog = state.active_dialog.as_ref()?;
    let cancel_text = i18n::t("common.cancel");
    let close_text = i18n::t("common.close");

    let cd = match dialog {
        ActiveDialog::Confirm { title, body, .. } => ContentDialog::new()
            .is_open(true)
            .title(title.clone())
            .primary_button_text(i18n::t("common.on"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Primary)
            .content(
                TextBlock::new()
                    .text(body.clone())
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::End { targets } => {
            let names: String = targets
                .iter()
                .take(5)
                .map(|t| format!("{} (PID {})", t.name, t.pid))
                .collect::<Vec<_>>()
                .join(", ");
            let extra = if targets.len() > 5 {
                format!(" +{}", targets.len() - 5)
            } else {
                String::new()
            };
            ContentDialog::new()
                .is_open(true)
                .title(i18n::t("common.endProcess"))
                .primary_button_text(i18n::t("common.endProcess"))
                .close_button_text(cancel_text)
                .default_button(ContentDialogButton::Close)
                .content(
                    TextBlock::new()
                        .text(format!("{names}{extra}"))
                        .font_family(SANS)
                        .font_size(13.0)
                        .foreground(argb(pal.ink2)),
                )
        }

        ActiveDialog::EndTree { target } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("common.endProcessTree"))
            .primary_button_text(i18n::t("common.endProcessTree"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(format!("{} (PID {})", target.name, target.pid))
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::Priority {
            targets,
            base,
            io,
            mem,
            cpu_sets,
        } => {
            let target_summary = targets
                .first()
                .map(|t| format!("{} (PID {})", t.name, t.pid))
                .unwrap_or_default();

            let base_choices = [
                (Priority::Idle, i18n::t("processes.priority.idle")),
                (Priority::BelowNormal, i18n::t("processes.priority.belowNormal")),
                (Priority::Normal, i18n::t("processes.priority.normal")),
                (Priority::AboveNormal, i18n::t("processes.priority.aboveNormal")),
                (Priority::High, i18n::t("processes.priority.high")),
                (Priority::Realtime, i18n::t("processes.priority.realtime")),
            ];
            let base_idx = base_choices.iter().position(|(p, _)| p == base).unwrap_or(2);
            let base_labels: Vec<String> = base_choices.iter().map(|(_, l)| l.clone()).collect();

            let io_choices = [
                (IoPriority::VeryLow, i18n::t("processes.ioPriority.veryLow")),
                (IoPriority::Low, i18n::t("processes.ioPriority.low")),
                (IoPriority::Normal, i18n::t("processes.ioPriority.normal")),
                (IoPriority::High, i18n::t("processes.ioPriority.high")),
            ];
            let io_idx = io_choices.iter().position(|(p, _)| p == io).unwrap_or(2);
            let io_labels: Vec<String> = io_choices.iter().map(|(_, l)| l.clone()).collect();

            let mem_choices = [
                (MemoryPriority::VeryLow, i18n::t("processes.memoryPriority.veryLow")),
                (MemoryPriority::Low, i18n::t("processes.memoryPriority.low")),
                (MemoryPriority::Medium, i18n::t("processes.memoryPriority.medium")),
                (MemoryPriority::BelowNormal, i18n::t("processes.memoryPriority.belowNormal")),
                (MemoryPriority::Normal, i18n::t("processes.memoryPriority.normal")),
            ];
            let mem_idx = mem_choices.iter().position(|(p, _)| p == mem).unwrap_or(4);
            let mem_labels: Vec<String> = mem_choices.iter().map(|(_, l)| l.clone()).collect();

            let cpu_choices = [
                (CpuSets::All, i18n::t("processes.cpuSets.all")),
                (CpuSets::Performance, i18n::t("processes.cpuSets.performance")),
                (CpuSets::Efficient, i18n::t("processes.cpuSets.efficient")),
            ];
            let cpu_idx = cpu_choices.iter().position(|(p, _)| p == cpu_sets).unwrap_or(0);
            let cpu_labels: Vec<String> = cpu_choices.iter().map(|(_, l)| l.clone()).collect();

            let base_opts = [
                Priority::Idle,
                Priority::BelowNormal,
                Priority::Normal,
                Priority::AboveNormal,
                Priority::High,
                Priority::Realtime,
            ];
            let io_opts = [
                IoPriority::VeryLow,
                IoPriority::Low,
                IoPriority::Normal,
                IoPriority::High,
            ];
            let mem_opts = [
                MemoryPriority::VeryLow,
                MemoryPriority::Low,
                MemoryPriority::Medium,
                MemoryPriority::BelowNormal,
                MemoryPriority::Normal,
            ];
            let cpu_opts = [
                CpuSets::All,
                CpuSets::Performance,
                CpuSets::Efficient,
            ];

            ContentDialog::new()
                .is_open(true)
                .title(i18n::t("details.priority"))
                .primary_button_text(i18n::t("common.marks.save"))
                .close_button_text(cancel_text)
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new().spacing(10.0).children((
                        TextBlock::new()
                            .text(target_summary)
                            .font_family(MONO)
                            .font_size(12.0)
                            .foreground(argb(pal.ink2)),
                        labeled_combo(
                            &i18n::t("details.priority"),
                            base_labels,
                            base_idx,
                            cx.callback(move |idx: Option<usize>| {
                                Message::PriorityBaseChanged(
                                    base_opts[idx.unwrap_or(2).min(base_opts.len() - 1)],
                                )
                            }),
                            pal,
                        ),
                        labeled_combo(
                            &i18n::t("processes.column.ioPriority.label"),
                            io_labels,
                            io_idx,
                            cx.callback(move |idx: Option<usize>| {
                                Message::PriorityIoChanged(
                                    io_opts[idx.unwrap_or(2).min(io_opts.len() - 1)],
                                )
                            }),
                            pal,
                        ),
                        labeled_combo(
                            &i18n::t("processes.column.memoryPriority.label"),
                            mem_labels,
                            mem_idx,
                            cx.callback(move |idx: Option<usize>| {
                                Message::PriorityMemChanged(
                                    mem_opts[idx.unwrap_or(4).min(mem_opts.len() - 1)],
                                )
                            }),
                            pal,
                        ),
                        labeled_combo(
                            &i18n::t("performance.cpu.coreType"),
                            cpu_labels,
                            cpu_idx,
                            cx.callback(move |idx: Option<usize>| {
                                Message::PriorityCpuSetsChanged(
                                    cpu_opts[idx.unwrap_or(0).min(cpu_opts.len() - 1)],
                                )
                            }),
                            pal,
                        ),
                    )),
                )
        }

        ActiveDialog::Suspend { targets, suspend } => {
            let title = if *suspend {
                i18n::t("processes.menu.suspend")
            } else {
                i18n::t("processes.menu.resume")
            };
            let body = targets
                .iter()
                .take(4)
                .map(|t| format!("{} (PID {})", t.name, t.pid))
                .collect::<Vec<_>>()
                .join(", ");
            ContentDialog::new()
                .is_open(true)
                .title(title.clone())
                .primary_button_text(title)
                .close_button_text(cancel_text)
                .default_button(ContentDialogButton::Close)
                .content(
                    TextBlock::new()
                        .text(body)
                        .font_family(SANS)
                        .font_size(13.0)
                        .foreground(argb(pal.ink2)),
                )
        }

        ActiveDialog::RestartExplorer { .. } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("tasks.explorer.title"))
            .primary_button_text(i18n::t("tasks.explorer.restart"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(i18n::t("tasks.explorer.confirm"))
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::Debug { target } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("processes.menu.debug"))
            .primary_button_text(i18n::t("processes.menu.debug"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(format!("{} (PID {})", target.name, target.pid))
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::SignOut { user_name, .. } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("processes.user.signOut.action"))
            .primary_button_text(i18n::t("processes.user.signOut.action"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(user_name.clone())
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::Task {
            command,
            admin,
            all_privileges,
        } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("tasks.title"))
            .primary_button_text(i18n::t("tasks.run"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Primary)
            .content(
                StackPanel::new().spacing(10.0).children((
                    TextBlock::new()
                        .text(i18n::t("tasks.description"))
                        .font_family(SANS)
                        .font_size(12.5)
                        .foreground(argb(pal.ink2)),
                    TextBox::new()
                        .automation_name(i18n::t("tasks.command"))
                        .placeholder_text(i18n::t("tasks.placeholder"))
                        .text(command.clone())
                        .on_text_changed(
                            cx.callback(|s: Rc<str>| Message::TaskCommandChanged(s.to_string())),
                        ),
                    CheckBox::new()
                        .automation_name(i18n::t("tasks.administrator"))
                        .content(i18n::t("tasks.administrator"))
                        .is_checked(*admin)
                        .on_click(cx.message(Message::TaskAdminToggled)),
                    CheckBox::new()
                        .automation_name(i18n::t("tasks.allPrivileges"))
                        .content(i18n::t("tasks.allPrivileges"))
                        .is_checked(*all_privileges)
                        .on_click(cx.message(Message::TaskAllPrivsToggled)),
                )),
            ),

        ActiveDialog::TaskDanger { command, .. } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("tasks.danger.title"))
            .primary_button_text(i18n::t("tasks.run"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                StackPanel::new().spacing(8.0).children((
                    TextBlock::new()
                        .text(i18n::t("tasks.danger.intro"))
                        .font_family(SANS)
                        .font_size(12.5)
                        .foreground(argb(pal.danger)),
                    TextBlock::new()
                        .text(command.clone())
                        .font_family(MONO)
                        .font_size(12.0)
                        .foreground(argb(pal.ink)),
                )),
            ),

        ActiveDialog::Inspector {
            target,
            kind,
            report,
        } => {
            let kind_buttons: Vec<View> = InspectKind::ALL
                .into_iter()
                .map(|k| {
                    let label = match k {
                        InspectKind::Handles => i18n::t("processes.column.handles.label"),
                        InspectKind::Files => i18n::t("details.section.location"),
                        InspectKind::Modules => i18n::t("details.inspector.modules"),
                        InspectKind::Threads => i18n::t("processes.column.threads.label"),
                    };
                    Button::new()
                        .automation_name(label.clone())
                        .style(if *kind == k {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
                        .content(label)
                        .on_click(cx.message(Message::InspectorKindChanged(k)))
                        .into()
                })
                .collect();

            let body_view: View = match report {
                None => TextBlock::new()
                    .text(i18n::t("shell.loadingProcesses"))
                    .font_family(SANS)
                    .font_size(12.0)
                    .foreground(argb(pal.ink2))
                    .into(),
                Some(rep) => {
                    let lines: Vec<View> = rep
                        .entries
                        .iter()
                        .take(150)
                        .map(|entry| {
                            let line = match entry {
                                InspectEntry::File { value, path, .. } => format!(
                                    "0x{value:X}  {}",
                                    path.as_deref().unwrap_or("—")
                                ),
                                InspectEntry::Handle {
                                    value,
                                    object_type,
                                    name,
                                    ..
                                } => format!(
                                    "0x{value:X}  [{}]  {}",
                                    object_type.as_deref().unwrap_or("?"),
                                    name.as_deref().unwrap_or("")
                                ),
                                InspectEntry::Module { base, size, path } => format!(
                                    "0x{base:X} ({} KB)  {}",
                                    size.unwrap_or(0) / 1024,
                                    path.as_deref().unwrap_or("—")
                                ),
                                InspectEntry::Thread {
                                    tid,
                                    priority,
                                    cpu_ms,
                                    switches,
                                    ..
                                } => format!(
                                    "TID {tid}  prio={priority}  cpu={cpu_ms}ms  sw={switches}"
                                ),
                            };
                            TextBlock::new()
                                .text(line)
                                .font_family(MONO)
                                .font_size(11.5)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .foreground(argb(pal.ink))
                                .into()
                        })
                        .collect();
                    ScrollViewer::new()
                        .height(300.0)
                        .content(StackPanel::new().spacing(4.0).children(lines))
                        .into()
                }
            };

            ContentDialog::new()
                .is_open(true)
                .title(format!("{} — {} (PID {})", i18n::t("details.inspector.title"), target.name, target.pid))
                .close_button_text(close_text)
                .content(
                    StackPanel::new().spacing(10.0).children((
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(6.0)
                            .children(kind_buttons),
                        body_view,
                    )),
                )
        }

        ActiveDialog::Columns { search, category } => {
            let cat_buttons: Vec<View> = std::iter::once("all")
                .chain(columns::CATEGORIES.into_iter())
                .map(|cat| {
                    let active = category == cat;
                    let label = if cat == "all" {
                        i18n::t("performance.cpu.filterAll")
                    } else {
                        i18n::t(&format!("processes.columns.category.{cat}"))
                    };
                    Button::new()
                        .automation_name(label.clone())
                        .style(if active {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                        .content(label)
                        .on_click(cx.message(Message::ColumnCategorySelected(cat.to_owned())))
                        .into()
                })
                .collect();

            let matching = columns::matching(category, search);
            let selected = state.columns.ordered_selected();
            let col_rows: Vec<View> = matching
                .into_iter()
                .map(|def| {
                    let key = def.key.to_owned();
                    let is_on = selected.contains(&def.key);
                    let lbl = column_label(def.col);
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                        .column_spacing(6.0)
                        .children((
                            CheckBox::new()
                                .grid_column(0)
                                .automation_name(lbl.clone())
                                .content(lbl.clone())
                                .is_checked(is_on)
                                .on_click(cx.message(Message::ToggleColumn(key.clone()))),
                            Button::new()
                                .grid_column(1)
                                .automation_name(format!("{}: {}", i18n::t("processes.columns.moveUp"), lbl))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .content("↑")
                                .on_click(cx.message(Message::MoveColumn {
                                    key: key.clone(),
                                    up: true,
                                })),
                            Button::new()
                                .grid_column(2)
                                .automation_name(format!("{}: {}", i18n::t("processes.columns.moveDown"), lbl))
                                .style(ButtonStyle::Subtle)
                                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                                .content("↓")
                                .on_click(cx.message(Message::MoveColumn { key, up: false })),
                        ))
                        .into()
                })
                .collect();

            ContentDialog::new()
                .is_open(true)
                .title(i18n::t("processes.columns.choose"))
                .primary_button_text(close_text)
                .secondary_button_text(i18n::t("processes.columns.reset"))
                .content(
                    StackPanel::new().spacing(8.0).children((
                        TextBox::new()
                            .automation_name(i18n::t("shell.search.short"))
                            .placeholder_text(i18n::t("shell.search.short"))
                            .text(search.clone())
                            .on_text_changed(cx.callback(|s: Rc<str>| {
                                Message::ColumnSearchChanged(s.to_string())
                            })),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(4.0)
                            .children(cat_buttons),
                        ScrollViewer::new()
                            .height(280.0)
                            .content(StackPanel::new().spacing(4.0).children(col_rows)),
                    )),
                )
        }

        ActiveDialog::Visibility {
            keep_text,
            hide_text,
        } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("processes.visibility.edit"))
            .primary_button_text(i18n::t("common.marks.save"))
            .close_button_text(cancel_text)
            .content(
                StackPanel::new().spacing(10.0).children((
                    TextBlock::new()
                        .text(i18n::t("processes.visibility.namesHint"))
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.ink2)),
                    TextBlock::new()
                        .text(i18n::t("processes.visibility.keep"))
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.ink)),
                    TextBox::new()
                        .automation_name(i18n::t("processes.visibility.keep"))
                        .text(keep_text.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::VisibilityKeepChanged(s.to_string())
                        })),
                    TextBlock::new()
                        .text(i18n::t("processes.visibility.hide"))
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.ink)),
                    TextBox::new()
                        .automation_name(i18n::t("processes.visibility.hide"))
                        .text(hide_text.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::VisibilityHideChanged(s.to_string())
                        })),
                )),
            ),

        ActiveDialog::Featured { input } => {
            let entries: Vec<View> = state
                .featured
                .names()
                .iter()
                .map(|name| {
                    let n = name.clone();
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(name.clone())
                                .font_family(MONO)
                                .font_size(12.0)
                                .foreground(argb(pal.ink))
                                .vertical_alignment(VerticalAlignment::Center),
                            Button::new()
                                .grid_column(1)
                                .automation_name(format!("{} {name}", i18n::t("common.delete")))
                                .style(ButtonStyle::Subtle)
                                .content(i18n::t("common.delete"))
                                .on_click(cx.message(Message::FeaturedRemove(n))),
                        ))
                        .into()
                })
                .collect();

            ContentDialog::new()
                .is_open(true)
                .title(i18n::t("processes.featured.title"))
                .close_button_text(close_text)
                .content(
                    StackPanel::new().spacing(10.0).children((
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto])
                            .column_spacing(8.0)
                            .children((
                                TextBox::new()
                                    .grid_column(0)
                                    .automation_name(i18n::t("processes.featured.title"))
                                    .placeholder_text("argus.exe")
                                    .text(input.clone())
                                    .on_text_changed(cx.callback(|s: Rc<str>| {
                                        Message::FeaturedInputChanged(s.to_string())
                                    })),
                                Button::new()
                                    .grid_column(1)
                                    .automation_name(i18n::t("common.enable"))
                                    .style(ButtonStyle::Accent)
                                    .content("+")
                                    .on_click(cx.message(Message::FeaturedAdd)),
                            )),
                        ScrollViewer::new()
                            .height(200.0)
                            .content(StackPanel::new().spacing(4.0).children(entries)),
                    )),
                )
        }

        ActiveDialog::Note { image_name, text } => ContentDialog::new()
            .is_open(true)
            .title(format!("{} — {image_name}", i18n::t("common.marks.note")))
            .primary_button_text(i18n::t("common.marks.save"))
            .close_button_text(cancel_text)
            .content(
                TextBox::new()
                    .automation_name(i18n::t("common.marks.note"))
                    .placeholder_text(i18n::t("common.marks.placeholder"))
                    .text(text.clone())
                    .on_text_changed(
                        cx.callback(|s: Rc<str>| Message::NoteTextChanged(s.to_string())),
                    ),
            ),

        ActiveDialog::DeleteService { name, display_name } => ContentDialog::new()
            .is_open(true)
            .title(format!("{} — {display_name}", i18n::t("common.delete")))
            .primary_button_text(i18n::t("common.delete"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(format!("{display_name} ({name})"))
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::DeleteStartup { name, .. } => ContentDialog::new()
            .is_open(true)
            .title(format!("{} — {name}", i18n::t("common.delete")))
            .primary_button_text(i18n::t("common.delete"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(name.clone())
                    .font_family(SANS)
                    .font_size(13.0)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::CloseConnection {
            local,
            local_port,
            remote,
            remote_port,
        } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("connections.menu.close"))
            .primary_button_text(i18n::t("common.close"))
            .close_button_text(cancel_text)
            .default_button(ContentDialogButton::Close)
            .content(
                TextBlock::new()
                    .text(format!("{local}:{local_port} → {remote}:{remote_port}"))
                    .font_family(MONO)
                    .font_size(12.5)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::FileLock {
            path,
            checking,
            report,
        } => {
            let results: View = if *checking {
                TextBlock::new()
                    .text(i18n::t("fileLock.checking"))
                    .font_family(SANS)
                    .font_size(12.0)
                    .foreground(argb(pal.ink2))
                    .into()
            } else if let Some(rep) = report {
                match rep {
                    Err(e) => TextBlock::new()
                        .text(e.clone())
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.danger))
                        .into(),
                    Ok(r) if r.lockers.is_empty() => TextBlock::new()
                        .text(i18n::t("fileLock.none"))
                        .font_family(SANS)
                        .font_size(12.0)
                        .foreground(argb(pal.ink2))
                        .into(),
                    Ok(r) => {
                        let rows: Vec<View> = r
                            .lockers
                            .iter()
                            .map(|l| {
                                Grid::new()
                                    .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                                    .column_spacing(6.0)
                                    .children((
                                        TextBlock::new()
                                            .grid_column(0)
                                            .text(format!("{} (PID {})", l.app_name, l.pid))
                                            .font_family(MONO)
                                            .font_size(11.5)
                                            .text_trimming(TextTrimming::CharacterEllipsis)
                                            .foreground(argb(pal.ink))
                                            .vertical_alignment(VerticalAlignment::Center),
                                        Button::new()
                                            .grid_column(1)
                                            .automation_name(i18n::t("fileLock.showProcess"))
                                            .style(ButtonStyle::Subtle)
                                            .content(i18n::t("fileLock.showProcess"))
                                            .on_click(cx.message(Message::FileLockShowProcess(l.pid))),
                                        Button::new()
                                            .grid_column(2)
                                            .automation_name(i18n::t("fileLock.end"))
                                            .style(ButtonStyle::Accent)
                                            .content(i18n::t("fileLock.end"))
                                            .on_click(cx.message(Message::FileLockEndProcess {
                                                pid: l.pid,
                                                create_time: l.create_time,
                                                name: l.app_name.clone(),
                                            })),
                                    ))
                                    .into()
                            })
                            .collect();
                        ScrollViewer::new()
                            .height(220.0)
                            .content(StackPanel::new().spacing(6.0).children(rows))
                            .into()
                    }
                }
            } else {
                TextBlock::new()
                    .text(i18n::t("fileLock.intro"))
                    .font_family(SANS)
                    .font_size(12.0)
                    .foreground(argb(pal.ink3))
                    .into()
            };

            ContentDialog::new()
                .is_open(true)
                .title(i18n::t("fileLock.title"))
                .close_button_text(close_text)
                .content(
                    StackPanel::new().spacing(10.0).children((
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto])
                            .column_spacing(8.0)
                            .children((
                                TextBox::new()
                                    .grid_column(0)
                                    .automation_name(i18n::t("fileLock.title"))
                                    .placeholder_text(r"C:\path\to\file")
                                    .text(path.clone())
                                    .on_text_changed(cx.callback(|s: Rc<str>| {
                                        Message::FileLockPathChanged(s.to_string())
                                    })),
                                Button::new()
                                    .grid_column(1)
                                    .automation_name(i18n::t("fileLock.recheck"))
                                    .style(ButtonStyle::Accent)
                                    .content(i18n::t("fileLock.recheck"))
                                    .on_click(cx.message(Message::FileLockScan)),
                            )),
                        results,
                    )),
                )
        }

        ActiveDialog::Update => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.update.check"))
            .close_button_text(close_text)
            .content(
                TextBlock::new()
                    .text(crate::host_lifecycle::updater_security_summary())
                    .font_family(SANS)
                    .font_size(13.0)
                    .text_wrapping(TextWrapping::Wrap)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::License => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.about.license.title"))
            .close_button_text(close_text)
            .content(
                ScrollViewer::new().height(320.0).content(
                    TextBlock::new()
                        .text(include_str!("../../LICENSE"))
                        .font_family(MONO)
                        .font_size(11.0)
                        .text_wrapping(TextWrapping::Wrap)
                        .foreground(argb(pal.ink2)),
                ),
            ),

        ActiveDialog::Notices => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.about.notices.title"))
            .close_button_text(close_text)
            .content(
                ScrollViewer::new().height(320.0).content(
                    TextBlock::new()
                        .text(include_str!("../../THIRD-PARTY-NOTICES.txt"))
                        .font_family(MONO)
                        .font_size(11.0)
                        .text_wrapping(TextWrapping::Wrap)
                        .foreground(argb(pal.ink2)),
                ),
            ),

        ActiveDialog::Shortcuts => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.shortcuts.title"))
            .close_button_text(close_text)
            .content(
                ScrollViewer::new().height(300.0).content(
                    StackPanel::new().spacing(6.0).children((
                        shortcut_line("Ctrl+1..9", &i18n::t("settings.shortcuts.navigation"), pal),
                        shortcut_line("Ctrl+Tab / Ctrl+Shift+Tab", &i18n::t("settings.shortcuts.cyclePages"), pal),
                        shortcut_line("Ctrl+F", &i18n::t("settings.shortcuts.search"), pal),
                        shortcut_line("Ctrl+N", &i18n::t("settings.shortcuts.runTask"), pal),
                        shortcut_line("Alt+E / Delete / Shift+Delete", &i18n::t("settings.shortcuts.end"), pal),
                        shortcut_line("↑ / ↓ / PageUp / PageDown / Home / End", &i18n::t("settings.shortcuts.select"), pal),
                        shortcut_line("Ctrl+A / Ctrl+C / Ctrl+Shift+C", &i18n::t("settings.shortcuts.copyDetails"), pal),
                        shortcut_line("← / → / + / − / 0 / Esc", &i18n::t("settings.shortcuts.history"), pal),
                    )),
                ),
            ),

        ActiveDialog::HistoryRange { from_text, to_text } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("history.range.custom"))
            .primary_button_text(i18n::t("common.marks.save"))
            .close_button_text(cancel_text)
            .content(
                StackPanel::new().spacing(8.0).children((
                    TextBox::new()
                        .automation_name(i18n::t("history.earliest"))
                        .placeholder_text("YYYY-MM-DD HH:MM")
                        .text(from_text.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::HistoryRangeFromChanged(s.to_string())
                        })),
                    TextBox::new()
                        .automation_name(i18n::t("history.now"))
                        .placeholder_text("YYYY-MM-DD HH:MM")
                        .text(to_text.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::HistoryRangeToChanged(s.to_string())
                        })),
                )),
            ),

        ActiveDialog::Onboarding { step } => {
            let steps = [
                i18n::t("onboarding.welcome.title"),
                i18n::t("onboarding.display.title"),
                i18n::t("onboarding.privilege.title"),
            ];
            let current = steps[(*step).min(steps.len() - 1)].clone();
            ContentDialog::new()
                .is_open(true)
                .title(format!("{} ({}/{})", current, step + 1, steps.len()))
                .primary_button_text(i18n::t("onboarding.finish"))
                .close_button_text(i18n::t("onboarding.skip"))
                .content(
                    StackPanel::new().spacing(10.0).children((
                        TextBlock::new()
                            .text(i18n::t("settings.about.tagline"))
                            .font_family(SANS)
                            .font_size(13.0)
                            .text_wrapping(TextWrapping::Wrap)
                            .foreground(argb(pal.ink2)),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .children((
                                Button::new()
                                    .automation_name(i18n::t("onboarding.back"))
                                    .style(ButtonStyle::Subtle)
                                    .is_enabled(*step > 0)
                                    .content(i18n::t("onboarding.back"))
                                    .on_click(cx.message(Message::OnboardingStep(step.saturating_sub(1)))),
                                Button::new()
                                    .automation_name(i18n::t("onboarding.next"))
                                    .style(ButtonStyle::Accent)
                                    .is_enabled(*step + 1 < steps.len())
                                    .content(i18n::t("onboarding.next"))
                                    .on_click(cx.message(Message::OnboardingStep((*step + 1).min(steps.len() - 1)))),
                            )),
                    )),
                )
        }

        ActiveDialog::WhatsNew => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.about.whatsNew"))
            .close_button_text(close_text)
            .content(
                TextBlock::new()
                    .text(format!("Argus v{} — {}", env!("CARGO_PKG_VERSION"), i18n::t("settings.about.tagline")))
                    .font_family(SANS)
                    .font_size(13.0)
                    .text_wrapping(TextWrapping::Wrap)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::Fonts { sans, mono } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.appearance.familyTitle"))
            .primary_button_text(i18n::t("common.marks.save"))
            .close_button_text(cancel_text)
            .content(
                StackPanel::new().spacing(10.0).children((
                    TextBox::new()
                        .automation_name(i18n::t("settings.appearance.familyTitle"))
                        .placeholder_text("Segoe UI Variable Text")
                        .text(sans.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::FontsSansChanged(s.to_string())
                        })),
                    TextBox::new()
                        .automation_name(i18n::t("settings.appearance.monoTitle"))
                        .placeholder_text("Cascadia Mono")
                        .text(mono.clone())
                        .on_text_changed(cx.callback(|s: Rc<str>| {
                            Message::FontsMonoChanged(s.to_string())
                        })),
                )),
            ),

        ActiveDialog::PortableCleanup => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.portableCleanup.title"))
            .close_button_text(close_text)
            .content(
                TextBlock::new()
                    .text(i18n::t("shell.portable.body"))
                    .font_family(SANS)
                    .font_size(12.5)
                    .text_wrapping(TextWrapping::Wrap)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::HardwareSupport { markdown } => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("settings.hardwareSupport.title"))
            .primary_button_text(i18n::t("common.edit.copy"))
            .close_button_text(close_text)
            .content(
                ScrollViewer::new().height(300.0).content(
                    TextBlock::new()
                        .text(markdown.clone())
                        .font_family(MONO)
                        .font_size(11.0)
                        .text_wrapping(TextWrapping::Wrap)
                        .foreground(argb(pal.ink2)),
                ),
            ),

        ActiveDialog::HideTray => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("components.tray.hide.title"))
            .primary_button_text(i18n::t("components.tray.hide.confirm"))
            .close_button_text(cancel_text)
            .content(
                TextBlock::new()
                    .text(i18n::t("components.tray.hide.body"))
                    .font_family(SANS)
                    .font_size(13.0)
                    .text_wrapping(TextWrapping::Wrap)
                    .foreground(argb(pal.ink2)),
            ),

        ActiveDialog::CloseQuit => ContentDialog::new()
            .is_open(true)
            .title(i18n::t("components.tray.closeQuit.title"))
            .primary_button_text(i18n::t("components.tray.closeQuit.keep"))
            .secondary_button_text(i18n::t("components.tray.closeQuit.quit"))
            .close_button_text(cancel_text)
            .content(
                TextBlock::new()
                    .text(i18n::t("components.tray.closeQuit.body.both"))
                    .font_family(SANS)
                    .font_size(13.0)
                    .text_wrapping(TextWrapping::Wrap)
                    .foreground(argb(pal.ink2)),
            ),
    };

    Some(cd.on_closed(cx.callback(Message::DialogClosed)))
}

fn shortcut_line(keys: &str, desc: &str, pal: Palette) -> View {
    Grid::new()
        .columns([GridLength::Pixel(200.0), GridLength::STAR])
        .column_spacing(12.0)
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(keys)
                .font_family(MONO)
                .font_size(11.5)
                .foreground(argb(pal.accent)),
            TextBlock::new()
                .grid_column(1)
                .text(desc)
                .font_family(SANS)
                .font_size(12.0)
                .text_wrapping(TextWrapping::Wrap)
                .foreground(argb(pal.ink2)),
        ))
        .into()
}

fn labeled_combo(
    label: &str,
    items: Vec<String>,
    selected: usize,
    on_change: Callback<Option<usize>>,
    pal: Palette,
) -> View {
    Grid::new()
        .columns([GridLength::Pixel(140.0), GridLength::STAR])
        .column_spacing(8.0)
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(label)
                .font_family(SANS)
                .font_size(12.5)
                .foreground(argb(pal.ink))
                .vertical_alignment(VerticalAlignment::Center),
            ComboBox::new()
                .grid_column(1)
                .automation_name(label)
                .items_source(items)
                .selected_index(Some(selected))
                .on_selection_changed(on_change),
        ))
        .into()
}
