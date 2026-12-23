//! Complete Settings page (all 10 searchable sections matching `src-gpui`) and full About page.

use std::rc::Rc;
use std::sync::Arc;

use argus_core::Snapshot;
use argus_core::i18n::Locale;
use windows_canvas::{Canvas, ColorF, Invalidator, Rect, RoundedRect};
use windows_reactor::*;

use crate::i18n;
use crate::icons::glyph;
use crate::message::Message;
use crate::theme::{Palette, argb, argb_to_colorf};

const SANS: &str = "Segoe UI Variable Text";
const MONO: &str = "Cascadia Mono";

fn locale_display_name(locale: Locale) -> &'static str {
    match locale {
        Locale::ZhCn => "简体中文",
        Locale::ZhTw => "繁體中文",
        Locale::EnUs => "English",
        Locale::EsEs => "Español",
        Locale::DeDe => "Deutsch",
        Locale::JaJp => "日本語",
        Locale::KoKr => "한국어",
        Locale::FrFr => "Français",
        Locale::RuRu => "Русский",
        Locale::TrTr => "Türkçe",
        Locale::PtBr => "Português (Brasil)",
        Locale::HeIl => "עברית",
        Locale::UkUa => "Українська",
        Locale::ArSa => "العربية",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    Language,
    Startup,
    Hotkey,
    Privilege,
    Motion,
    Data,
    Ai,
    Rules,
    Update,
    Transfer,
}

impl SettingsSection {
    pub const ALL: [Self; 10] = [
        Self::Language,
        Self::Startup,
        Self::Hotkey,
        Self::Privilege,
        Self::Motion,
        Self::Data,
        Self::Ai,
        Self::Rules,
        Self::Update,
        Self::Transfer,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::Startup => "startup",
            Self::Hotkey => "hotkey",
            Self::Privilege => "privilege",
            Self::Motion => "motion",
            Self::Data => "data",
            Self::Ai => "ai",
            Self::Rules => "rules",
            Self::Update => "update",
            Self::Transfer => "transfer",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Language => glyph::GLOBE,
            Self::Startup => glyph::STARTUP,
            Self::Hotkey => glyph::KEYBOARD,
            Self::Privilege => glyph::SHIELD,
            Self::Motion => glyph::ANIMATION,
            Self::Data => glyph::DATABASE,
            Self::Ai => glyph::STAR,
            Self::Rules => glyph::FILTER,
            Self::Update => glyph::SYNC,
            Self::Transfer => glyph::TRANSFER,
        }
    }
}

pub struct SettingsState {
    pub section: SettingsSection,
    pub search: String,
    /// 0 = Same as Windows, 1 = Light, 2 = Dark
    pub theme_choice: u8,
    /// 0 = Automatic, 1 = Always show, 2 = Hidden
    pub vitals_mode: u8,
    pub ui_scale: u32,
    pub font_size: u32,
    pub sans_font: String,
    pub mono_font: String,
    pub autostart: bool,
    pub start_hidden: bool,
    pub close_to_tray: bool,
    pub hotkey_enabled: bool,
    pub kernel_sensors: bool,
    pub animations_enabled: bool,
    pub history_enabled: bool,
    pub retention_days: u32,
    pub update_channel_beta: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: SettingsSection::Language,
            search: String::new(),
            theme_choice: 2,
            vitals_mode: 0,
            ui_scale: 100,
            font_size: 13,
            sans_font: "Segoe UI Variable Text".into(),
            mono_font: "Cascadia Mono".into(),
            autostart: false,
            start_hidden: false,
            close_to_tray: false,
            hotkey_enabled: false,
            kernel_sensors: false,
            animations_enabled: true,
            history_enabled: true,
            retention_days: 7,
            update_channel_beta: false,
        }
    }
}

pub fn build_settings_page<C: Component<Message = Message>>(
    state: &SettingsState,
    nav_side: bool,
    is_elevated: bool,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let q = state.search.trim().to_ascii_lowercase();
    let rail_items: Vec<View> = SettingsSection::ALL
        .into_iter()
        .filter_map(|sec| {
            let lbl = i18n::t(&format!("settings.sections.{}", sec.key()));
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
                    .on_click(cx.message(Message::SelectSettingsSection(sec)))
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
                    .on_text_changed(
                        cx.callback(|s: Rc<str>| Message::SettingsSearchChanged(s.to_string())),
                    ),
                StackPanel::new().spacing(3.0).children(rail_items),
            )),
        );

    let section_body = build_section_content(state, nav_side, is_elevated, pal, cx);

    Grid::new()
        .columns([GridLength::Pixel(236.0), GridLength::STAR])
        .children((
            rail,
            ScrollViewer::new().grid_column(1).content(
                Border::new()
                    .padding(Thickness::new(26.0, 20.0, 26.0, 24.0))
                    .content(section_body),
            ),
        ))
        .into()
}

fn build_section_content<C: Component<Message = Message>>(
    state: &SettingsState,
    nav_side: bool,
    is_elevated: bool,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let title = i18n::t(&format!("settings.sections.{}", state.section.key()));
    let heading = TextBlock::new()
        .text(title)
        .font_family(SANS)
        .font_size(20.0)
        .foreground(argb(pal.ink))
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0));

    let cards: Vec<View> = match state.section {
        SettingsSection::Language => {
            let locales: Vec<String> = Locale::ALL
                .iter()
                .map(|&l| locale_display_name(l).to_owned())
                .collect();
            let cur_idx = Locale::ALL
                .iter()
                .position(|&l| l == i18n::current_locale())
                .unwrap_or(2);
            vec![
                fluent_setting_card(
                    glyph::GLOBE,
                    &i18n::t("settings.language.title"),
                    &i18n::t("settings.about.diagnostics.language"),
                    ComboBox::new()
                        .automation_name(i18n::t("settings.language.title"))
                        .items_source(locales)
                        .selected_index(Some(cur_idx))
                        .on_selection_changed(cx.callback(Message::SetLocaleIndex))
                        .into(),
                    pal,
                ),
                fluent_setting_card(
                    glyph::THEME,
                    &i18n::t("settings.theme.title"),
                    "",
                    segmented_triple(
                        (&i18n::t("settings.theme.system"), state.theme_choice == 0, cx.message(Message::SetThemeChoice(0))),
                        (&i18n::t("settings.theme.light"), state.theme_choice == 1, cx.message(Message::SetThemeChoice(1))),
                        (&i18n::t("settings.theme.dark"), state.theme_choice == 2, cx.message(Message::SetThemeChoice(2))),
                        pal,
                    ),
                    pal,
                ),
                fluent_setting_card(
                    glyph::SCALE,
                    &i18n::t("settings.appearance.scaleTitle"),
                    &i18n::t("settings.appearance.scaleDesc"),
                    numeric_stepper(
                        &format!("{}%", state.ui_scale),
                        &i18n::t("settings.appearance.scaleTitle"),
                        state.ui_scale != 100,
                        cx.message(Message::AdjustUiScale(-10)),
                        cx.message(Message::AdjustUiScale(10)),
                        cx.message(Message::ResetUiScale),
                        pal,
                    ),
                    pal,
                ),
                fluent_setting_card(
                    glyph::FONT,
                    &i18n::t("settings.appearance.fontTitle"),
                    &i18n::t("settings.appearance.fontDesc"),
                    numeric_stepper(
                        &format!("{} px", state.font_size),
                        &i18n::t("settings.appearance.fontTitle"),
                        state.font_size != 13,
                        cx.message(Message::AdjustFontSize(-1)),
                        cx.message(Message::AdjustFontSize(1)),
                        cx.message(Message::ResetFontSize),
                        pal,
                    ),
                    pal,
                ),
                fluent_setting_card(
                    glyph::DOCUMENT,
                    &i18n::t("settings.appearance.familyTitle"),
                    &format!("{} · {}", state.sans_font, state.mono_font),
                    Button::new()
                        .automation_name(i18n::t("settings.appearance.familyTitle"))
                        .style(ButtonStyle::Subtle)
                        .content(i18n::t("settings.appearance.familyTitle"))
                        .on_click(cx.message(Message::OpenFontsDialog))
                        .into(),
                    pal,
                ),
                fluent_setting_card(
                    glyph::NAV_SIDE,
                    &i18n::t("settings.navigation.title"),
                    &i18n::t("settings.navigation.desc"),
                    segmented_pair(
                        &i18n::t("settings.navigation.side"),
                        &i18n::t("settings.navigation.top"),
                        nav_side,
                        cx.message(Message::SetNavSide(true)),
                        cx.message(Message::SetNavSide(false)),
                        pal,
                    ),
                    pal,
                ),
                fluent_setting_card(
                    glyph::PERFORMANCE,
                    &i18n::t("settings.vitals.title"),
                    &i18n::t("settings.vitals.desc"),
                    segmented_triple(
                        (&i18n::t("settings.vitals.auto"), state.vitals_mode == 0, cx.message(Message::SetVitalsMode(0))),
                        (&i18n::t("settings.vitals.show"), state.vitals_mode == 1, cx.message(Message::SetVitalsMode(1))),
                        (&i18n::t("settings.vitals.hide"), state.vitals_mode == 2, cx.message(Message::SetVitalsMode(2))),
                        pal,
                    ),
                    pal,
                ),
                fluent_setting_card(
                    glyph::FILTER,
                    &i18n::t("processes.visibility.toggle"),
                    &i18n::t("processes.visibility.description"),
                    Button::new()
                        .automation_name(i18n::t("processes.visibility.edit"))
                        .style(ButtonStyle::Subtle)
                        .content(i18n::t("processes.visibility.edit"))
                        .on_click(cx.message(Message::OpenVisibilityDialog))
                        .into(),
                    pal,
                ),
            ]
        }
        SettingsSection::Startup => vec![
            fluent_setting_card(
                glyph::STARTUP,
                &i18n::t("settings.startup.autostart.title"),
                &i18n::t("settings.startup.autostart.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.startup.autostart.title"))
                    .is_on(state.autostart)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("autostart".into())
                    }))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::NAV_TOP,
                &i18n::t("settings.startup.startPage.title"),
                &i18n::t("settings.startup.trayPage.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.startup.startPage.title"))
                    .is_on(state.start_hidden)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("start_hidden".into())
                    }))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::PIN,
                &i18n::t("settings.startup.closeToTray.title"),
                &i18n::t("settings.startup.closeToTray.desc"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.startup.closeToTray.title"))
                    .is_on(state.close_to_tray)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("close_to_tray".into())
                    }))
                    .into(),
                pal,
            ),
        ],
        SettingsSection::Hotkey => vec![
            fluent_setting_card(
                glyph::KEYBOARD,
                &i18n::t("settings.hotkey.title"),
                &i18n::t("settings.shortcuts.title"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.hotkey.title"))
                    .is_on(state.hotkey_enabled)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("hotkey".into())
                    }))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::BOOK,
                &i18n::t("settings.shortcuts.title"),
                &i18n::t("settings.hotkey.title"),
                Button::new()
                    .automation_name(i18n::t("settings.shortcuts.title"))
                    .style(ButtonStyle::Accent)
                    .content(i18n::t("settings.shortcuts.title"))
                    .on_click(cx.message(Message::OpenShortcutsDialog))
                    .into(),
                pal,
            ),
        ],
        SettingsSection::Privilege => vec![
            fluent_setting_card(
                glyph::SHIELD,
                &i18n::t("settings.sections.privilege"),
                &if is_elevated {
                    i18n::t("settings.about.admin")
                } else {
                    i18n::t("settings.about.standard")
                },
                TextBlock::new()
                    .text(if is_elevated {
                        i18n::t("shell.elevation.admin")
                    } else {
                        i18n::t("shell.elevation.standard")
                    })
                    .font_family(MONO)
                    .font_size(12.0)
                    .foreground(argb(pal.accent))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::CPU,
                &i18n::t("settings.sensors.title"),
                &i18n::t("settings.hardwareSupport.title"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.sensors.title"))
                    .is_on(state.kernel_sensors)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("kernel_sensors".into())
                    }))
                    .into(),
                pal,
            ),
        ],
        SettingsSection::Motion => vec![fluent_setting_card(
            glyph::ANIMATION,
            &i18n::t("settings.sections.motion"),
            &i18n::t("settings.data.intervalDesc"),
            ToggleSwitch::new()
                .automation_name(i18n::t("settings.sections.motion"))
                .is_on(state.animations_enabled)
                .on_toggled(cx.callback(|_: bool| {
                    Message::ToggleSettingBool("animations".into())
                }))
                .into(),
            pal,
        )],
        SettingsSection::Data => vec![
            fluent_setting_card(
                glyph::DATABASE,
                &i18n::t("settings.data.history.title"),
                &i18n::t("settings.data.history.on"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("settings.data.history.title"))
                    .is_on(state.history_enabled)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("history".into())
                    }))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::HISTORY,
                &i18n::t("settings.data.history.limit.title"),
                &i18n::t("settings.data.intervalDesc"),
                TextBlock::new()
                    .text(format!("{} d", state.retention_days))
                    .font_family(MONO)
                    .font_size(12.5)
                    .foreground(argb(pal.ink2))
                    .into(),
                pal,
            ),
        ],
        SettingsSection::Ai => vec![fluent_setting_card(
            glyph::STAR,
            &i18n::t("settings.ai.title"),
            &i18n::t("settings.sections.ai"),
            TextBlock::new()
                .text(i18n::t("common.off"))
                .font_family(MONO)
                .font_size(12.0)
                .foreground(argb(pal.ink2))
                .into(),
            pal,
        )],
        SettingsSection::Rules => vec![fluent_setting_card(
            glyph::FILTER,
            &i18n::t("settings.rules.title"),
            &i18n::t("processes.visibility.description"),
            Button::new()
                .automation_name(i18n::t("processes.visibility.edit"))
                .style(ButtonStyle::Subtle)
                .content(i18n::t("processes.visibility.edit"))
                .on_click(cx.message(Message::OpenVisibilityDialog))
                .into(),
            pal,
        )],
        SettingsSection::Update => vec![
            fluent_setting_card(
                glyph::SYNC,
                &i18n::t("settings.sections.update"),
                &i18n::t("common.build.test"),
                ToggleSwitch::new()
                    .automation_name(i18n::t("common.build.test"))
                    .is_on(state.update_channel_beta)
                    .on_toggled(cx.callback(|_: bool| {
                        Message::ToggleSettingBool("beta".into())
                    }))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::REFRESH,
                &i18n::t("settings.update.check"),
                &i18n::t("settings.sections.update"),
                Button::new()
                    .automation_name(i18n::t("settings.update.check"))
                    .style(ButtonStyle::Accent)
                    .content(i18n::t("settings.update.check"))
                    .on_click(cx.message(Message::OpenUpdateDialog))
                    .into(),
                pal,
            ),
        ],
        SettingsSection::Transfer => vec![
            fluent_setting_card(
                glyph::EXPORT,
                &i18n::t("settings.transfer.export"),
                &i18n::t("settings.sections.transfer"),
                Button::new()
                    .automation_name(i18n::t("settings.transfer.export"))
                    .style(ButtonStyle::Accent)
                    .content(i18n::t("settings.transfer.export"))
                    .on_click(cx.message(Message::ExportSettingsJson))
                    .into(),
                pal,
            ),
            fluent_setting_card(
                glyph::TRANSFER,
                &i18n::t("settings.transfer.import"),
                &i18n::t("settings.sections.transfer"),
                Button::new()
                    .automation_name(i18n::t("settings.transfer.import"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.transfer.import"))
                    .on_click(cx.message(Message::ImportSettingsJson))
                    .into(),
                pal,
            ),
        ],
    };

    let mut all = vec![heading.into()];
    all.extend(cards);
    StackPanel::new().spacing(8.0).children(all).into()
}

pub fn build_about_page<C: Component<Message = Message>>(
    snapshot: Option<&Arc<Snapshot>>,
    is_elevated: bool,
    pal: Palette,
    cx: &mut ViewContext<C>,
) -> View {
    let priv_desc = if is_elevated {
        i18n::t("settings.about.admin")
    } else {
        i18n::t("settings.about.standard")
    };
    let live_meta = snapshot
        .map(|s| {
            format!(
                "{} · {} · #{}",
                locale_display_name(i18n::current_locale()),
                std::env::consts::ARCH,
                s.seq
            )
        })
        .unwrap_or_else(|| {
            format!(
                "{} · {}",
                locale_display_name(i18n::current_locale()),
                std::env::consts::ARCH
            )
        });

    // Branded hero card with dot-matrix Argus emblem
    let hero_card = Border::new()
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(10.0)
        .padding(Thickness::new(22.0, 20.0, 22.0, 20.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .column_spacing(18.0)
                .children((
                    argus_emblem_canvas(pal),
                    StackPanel::new()
                        .grid_column(1)
                        .spacing(5.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(10.0)
                                .children((
                                    TextBlock::new()
                                        .text("Argus")
                                        .font_family(SANS)
                                        .font_size(24.0)
                                        .foreground(argb(pal.ink)),
                                    Border::new()
                                        .background(argb(pal.control))
                                        .border_brush(argb(pal.stroke))
                                        .border_thickness(1.0)
                                        .corner_radius(4.0)
                                        .padding(Thickness::new(7.0, 2.0, 7.0, 2.0))
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .content(
                                            TextBlock::new()
                                                .text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                                .font_family(MONO)
                                                .font_size(11.5)
                                                .foreground(argb(pal.accent)),
                                        ),
                                )),
                            TextBlock::new()
                                .text(i18n::t("settings.about.tagline"))
                                .font_family(SANS)
                                .font_size(13.0)
                                .text_wrapping(TextWrapping::Wrap)
                                .foreground(argb(pal.ink2)),
                            TextBlock::new()
                                .text(priv_desc)
                                .font_family(SANS)
                                .font_size(12.0)
                                .text_wrapping(TextWrapping::Wrap)
                                .foreground(argb(pal.ink3)),
                            TextBlock::new()
                                .text(format!("© Argus Contributors · {live_meta}"))
                                .font_family(MONO)
                                .font_size(11.0)
                                .foreground(argb(pal.ink3)),
                        )),
                    StackPanel::new()
                        .grid_column(2)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Top)
                        .children((
                            Button::new()
                                .automation_name(i18n::t("settings.about.whatsNew"))
                                .style(ButtonStyle::Accent)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .content(i18n::t("settings.about.whatsNew"))
                                .on_click(cx.message(Message::OpenWhatsNewDialog)),
                            Button::new()
                                .automation_name(i18n::t("settings.update.check"))
                                .style(ButtonStyle::Subtle)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .content(i18n::t("settings.update.check"))
                                .on_click(cx.message(Message::OpenUpdateDialog)),
                            Button::new()
                                .automation_name(i18n::t("settings.about.quit"))
                                .style(ButtonStyle::Subtle)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .content(i18n::t("settings.about.quit"))
                                .on_click(cx.message(Message::QuitApp)),
                        )),
                )),
        );

    // 2-column Website & GitHub Repository cards
    let website_card = link_group_card(
        0,
        glyph::GLOBE,
        &i18n::t("settings.about.links.website.title"),
        "argus.app",
        vec![
            (
                i18n::t("settings.about.links.website.download"),
                cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/releases".into())),
            ),
            (
                i18n::t("settings.about.links.website.guide"),
                cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor#readme".into())),
            ),
            (
                i18n::t("settings.about.links.website.changelog"),
                cx.message(Message::OpenWhatsNewDialog),
            ),
        ],
        pal,
    );

    let github_card = link_group_card(
        1,
        glyph::CODE,
        &i18n::t("settings.about.links.repository.title"),
        "github.com/nmetulev/argus-reactor",
        vec![
            (
                i18n::t("settings.about.links.repository.issues"),
                cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/issues".into())),
            ),
            (
                i18n::t("settings.about.links.repository.discussions"),
                cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/discussions".into())),
            ),
            (
                i18n::t("settings.about.links.repository.releases"),
                cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/releases".into())),
            ),
        ],
        pal,
    );

    let links_row = Grid::new()
        .columns([GridLength::STAR, GridLength::STAR])
        .column_spacing(12.0)
        .children((website_card, github_card));

    // Project and support section
    let support_heading = TextBlock::new()
        .text(i18n::t("settings.about.support"))
        .font_family(SANS)
        .font_size(16.0)
        .foreground(argb(pal.ink))
        .margin(Thickness::new(0.0, 6.0, 0.0, 0.0));

    let diag_card = fluent_setting_card(
        glyph::COPY,
        &i18n::t("settings.about.diagnostics.title"),
        &i18n::t("settings.about.diagnostics.desc"),
        Button::new()
            .automation_name(i18n::t("settings.about.diagnostics.copy"))
            .style(ButtonStyle::Accent)
            .content(i18n::t("settings.about.diagnostics.copy"))
            .on_click(cx.message(Message::CopyDiagnosticInfo))
            .into(),
        pal,
    );

    let community_card = fluent_setting_card(
        glyph::HEART,
        &i18n::t("settings.about.community.title"),
        &i18n::t("settings.about.discord.title"),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .automation_name(i18n::t("settings.about.discord.join"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.about.discord.join"))
                    .on_click(cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/discussions".into()))),
                Button::new()
                    .automation_name(i18n::t("settings.about.channel.join"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.about.channel.join"))
                    .on_click(cx.message(Message::OpenExternalUrl("https://github.com/nmetulev/argus-reactor/releases".into()))),
            ))
            .into(),
        pal,
    );

    let onboarding_card = fluent_setting_card(
        glyph::BOOK,
        &i18n::t("settings.about.onboarding.title"),
        &i18n::t("settings.about.onboarding.desc"),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .automation_name(i18n::t("settings.about.onboarding.open"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.about.onboarding.open"))
                    .on_click(cx.message(Message::OpenOnboardingDialog)),
                Button::new()
                    .automation_name(i18n::t("settings.shortcuts.title"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.shortcuts.title"))
                    .on_click(cx.message(Message::OpenShortcutsDialog)),
            ))
            .into(),
        pal,
    );

    let license_card = fluent_setting_card(
        glyph::DOCUMENT,
        &i18n::t("settings.about.license.title"),
        &i18n::t("settings.about.license.desc"),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .automation_name(i18n::t("settings.about.license.view"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.about.license.view"))
                    .on_click(cx.message(Message::OpenLicenseDialog)),
                Button::new()
                    .automation_name(i18n::t("settings.about.notices.view"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.about.notices.view"))
                    .on_click(cx.message(Message::OpenNoticesDialog)),
                Button::new()
                    .automation_name(i18n::t("settings.hardwareSupport.title"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.hardwareSupport.title"))
                    .on_click(cx.message(Message::OpenHardwareSupportDialog)),
                Button::new()
                    .automation_name(i18n::t("settings.portableCleanup.title"))
                    .style(ButtonStyle::Subtle)
                    .content(i18n::t("settings.portableCleanup.title"))
                    .on_click(cx.message(Message::OpenPortableCleanupDialog)),
            ))
            .into(),
        pal,
    );

    ScrollViewer::new()
        .content(
            Border::new()
                .padding(Thickness::new(26.0, 20.0, 26.0, 24.0))
                .content(
                    StackPanel::new().spacing(12.0).children((
                        hero_card,
                        links_row,
                        support_heading,
                        diag_card,
                        community_card,
                        onboarding_card,
                        license_card,
                    )),
                ),
        )
        .into()
}

fn argus_emblem_canvas(pal: Palette) -> View {
    let accent = argb_to_colorf(pal.accent);
    let win_bg = argb_to_colorf(pal.window_bg);
    let card_ov = argb_to_colorf(pal.layer_strong);
    let card_bg = ColorF::new(
        win_bg.r * (1.0 - card_ov.a) + card_ov.r * card_ov.a,
        win_bg.g * (1.0 - card_ov.a) + card_ov.g * card_ov.a,
        win_bg.b * (1.0 - card_ov.a) + card_ov.b * card_ov.a,
        1.0,
    );
    let badge_bg = ColorF::new(
        win_bg.r * 0.72,
        win_bg.g * 0.72,
        win_bg.b * 0.78,
        1.0,
    );
    let stroke = argb_to_colorf(pal.stroke_strong);
    let inv = Invalidator::new();
    let canvas = Canvas::invalidated(&inv, move |ctx| {
        ctx.clear(card_bg);
        let (w, h) = (ctx.width.max(60.0), ctx.height.max(60.0));
        let rr = RoundedRect::new(Rect::from_xywh(1.0, 1.0, w - 2.0, h - 2.0), 12.0, 12.0);
        let bg_brush = ctx.create_solid_brush(badge_bg)?;
        let stroke_brush = ctx.create_solid_brush(stroke)?;
        ctx.fill_rounded_rect(&rr, &bg_brush);
        ctx.draw_rounded_rect(&rr, &stroke_brush, 1.0);

        // 5x5 dot-matrix Argus "A" / eye emblem using Rect::from_xywh for crisp individual dots
        let pattern: [[f32; 5]; 5] = [
            [0.14, 0.30, 0.95, 0.30, 0.14],
            [0.24, 0.85, 0.45, 0.85, 0.24],
            [0.65, 0.95, 1.00, 0.95, 0.65],
            [0.85, 0.35, 0.30, 0.35, 0.85],
            [0.90, 0.16, 0.14, 0.16, 0.90],
        ];
        let pad = 12.0;
        let step_x = (w - pad * 2.0) / 4.0;
        let step_y = (h - pad * 2.0) / 4.0;
        for (r, row) in pattern.iter().enumerate() {
            for (c, &alpha) in row.iter().enumerate() {
                let radius = if r == 2 && c == 2 {
                    3.0
                } else if alpha >= 0.6 {
                    2.5
                } else {
                    1.9
                };
                let dot_color = ColorF::new(accent.r, accent.g, accent.b, alpha);
                let dot_brush = ctx.create_solid_brush(dot_color)?;
                let cx = pad + c as f32 * step_x;
                let cy = pad + r as f32 * step_y;
                ctx.fill_rounded_rect(
                    &RoundedRect::new(
                        Rect::from_xywh(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                        radius,
                        radius,
                    ),
                    &dot_brush,
                );
            }
        }
        Ok(())
    });
    Border::new()
        .grid_column(0)
        .width(60.0)
        .height(60.0)
        .vertical_alignment(VerticalAlignment::Center)
        .content(canvas)
        .into()
}

fn link_group_card(
    col: i32,
    icon: &str,
    title: &str,
    subtitle: &str,
    links: Vec<(String, Callback<()>)>,
    pal: Palette,
) -> View {
    let link_buttons: Vec<View> = links
        .into_iter()
        .map(|(label, cb)| {
            Button::new()
                .automation_name(label.clone())
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(10.0, 5.0, 10.0, 5.0))
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(5.0)
                        .children((
                            TextBlock::new()
                                .text(label)
                                .font_family(SANS)
                                .font_size(12.0),
                            FontIcon::new()
                                .glyph(glyph::EXTERNAL)
                                .font_size(10.0)
                                .vertical_alignment(VerticalAlignment::Center),
                        )),
                )
                .on_click(cb)
                .into()
        })
        .collect();

    Border::new()
        .grid_column(col)
        .background(argb(pal.layer_strong))
        .border_brush(argb(pal.stroke))
        .border_thickness(1.0)
        .corner_radius(8.0)
        .padding(Thickness::new(16.0, 14.0, 16.0, 14.0))
        .content(
            StackPanel::new().spacing(10.0).children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(10.0)
                    .children((
                        FontIcon::new()
                            .glyph(icon)
                            .font_size(16.0)
                            .foreground(argb(pal.accent))
                            .vertical_alignment(VerticalAlignment::Center),
                        StackPanel::new().spacing(1.0).children((
                            TextBlock::new()
                                .text(title)
                                .font_family(SANS)
                                .font_size(14.0)
                                .foreground(argb(pal.ink)),
                            TextBlock::new()
                                .text(subtitle)
                                .font_family(MONO)
                                .font_size(11.0)
                                .foreground(argb(pal.ink3)),
                        )),
                    )),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children(link_buttons),
            )),
        )
        .into()
}

fn seg_btn(label: &str, active: bool, on_click: Callback<()>) -> View {
    Button::new()
        .automation_name(label)
        .style(if active {
            ButtonStyle::Accent
        } else {
            ButtonStyle::Subtle
        })
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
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
                    seg_btn(left_label, left_active, on_left),
                    seg_btn(right_label, !left_active, on_right),
                )),
        )
        .into()
}

fn segmented_triple(
    a: (&str, bool, Callback<()>),
    b: (&str, bool, Callback<()>),
    c: (&str, bool, Callback<()>),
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
                    seg_btn(a.0, a.1, a.2),
                    seg_btn(b.0, b.1, b.2),
                    seg_btn(c.0, c.1, c.2),
                )),
        )
        .into()
}

fn numeric_stepper(
    value: &str,
    a11y_prefix: &str,
    can_reset: bool,
    on_dec: Callback<()>,
    on_inc: Callback<()>,
    on_reset: Callback<()>,
    pal: Palette,
) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(6.0)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            Button::new()
                .automation_name(format!("{a11y_prefix} −"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                .content("−")
                .on_click(on_dec),
            Border::new()
                .background(argb(pal.control))
                .border_brush(argb(pal.stroke))
                .border_thickness(1.0)
                .corner_radius(4.0)
                .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
                .vertical_alignment(VerticalAlignment::Center)
                .content(
                    TextBlock::new()
                        .text(value)
                        .font_family(MONO)
                        .font_size(12.5)
                        .foreground(argb(pal.ink)),
                ),
            Button::new()
                .automation_name(format!("{a11y_prefix} +"))
                .style(ButtonStyle::Subtle)
                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                .content("+")
                .on_click(on_inc),
            Button::new()
                .automation_name(i18n::t("settings.appearance.reset"))
                .style(ButtonStyle::Subtle)
                .is_enabled(can_reset)
                .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                .content(i18n::t("settings.appearance.reset"))
                .on_click(on_reset),
        ))
        .into()
}

fn fluent_setting_card(icon: &str, title: &str, desc: &str, control: View, pal: Palette) -> View {
    let mut text_items: Vec<View> = vec![
        TextBlock::new()
            .text(title)
            .font_family(SANS)
            .font_size(13.5)
            .foreground(argb(pal.ink))
            .into(),
    ];
    if !desc.is_empty() {
        text_items.push(
            TextBlock::new()
                .text(desc)
                .font_family(SANS)
                .font_size(11.5)
                .text_wrapping(TextWrapping::Wrap)
                .foreground(argb(pal.ink3))
                .into(),
        );
    }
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
                        .children(text_items),
                    Border::new()
                        .grid_column(2)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(control),
                )),
        )
        .into()
}
