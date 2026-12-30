/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The gui-config screens' render primitives (ticket #038 Card 3): the
//! select plumbing, the labeled selector row, the language/theme/backup
//! selects, the file-path row, the disabled input, the description and
//! warning families, and the checkbox rows. Each builder reproduces the
//! settings page's exact element names, padding, and notify positions; the
//! setup wizard adopts the select plumbing, the warning row, and the
//! backup-format select (ticket #052), while its file-path row keeps its
//! own builder (the Open Location button is settings-only). The shared
//! [`selector_row`] carries the old UI's `text-lg` select labels on both
//! pages (ticket #039).

use gpui::{Context, Div, ParentElement, SharedString, Stateful, Styled, StyledText, div, px, svg};

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects_view::ProjectsView;
use crate::settings_surface::{CheckboxField, OpenSelect, PickKind, SettingsSurface};
use crate::theme::Theme;
use crate::view_actions::{ScreenOf, on_settings_click, on_view_open_change};
use crate::widgets::button::Button;
use crate::widgets::form::{Checkbox, Select};
use crate::widgets::input::Input;

/// Shared plumbing for the gui-config `Select`s: item-handle resize,
/// trigger focus handle, open-state flag, and the weak-entity open/change
/// callbacks; each site supplies only its id, options, and setter.
#[allow(clippy::too_many_arguments)]
pub fn select<S, F>(
    screen: &mut S,
    theme: &Theme,
    id: &'static str,
    labels: Vec<SharedString>,
    selected: usize,
    variant: OpenSelect,
    on_set: F,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div>
where
    S: ScreenOf + SettingsSurface,
    F: Fn(&mut S, usize) + 'static,
{
    screen
        .select_item_fhs_mut()
        .resize_with(labels.len(), || cx.focus_handle());
    let trigger = screen.select_trigger_handle(cx);
    let open = *screen.open_select_mut() == Some(variant);
    Select::new(id, labels, selected, screen.select_item_fhs_mut())
        .trigger_handle(&trigger)
        .open(open)
        .on_open_change({
            let weak = cx.entity().downgrade();
            on_view_open_change(&weak, move |open, view, cx| {
                if let Some(screen) = <S as ScreenOf>::screen_of(view) {
                    screen.set_open_select(open.then_some(variant));
                    cx.notify();
                }
            })
        })
        .on_change({
            // Edge: index-first select change — the IndexAction family has
            // no core (view_actions module doc).
            let weak = cx.entity().downgrade();
            move |index, _window, app| {
                if let Some(view) = weak.clone().upgrade() {
                    view.update(app, |view, cx| {
                        if let Some(screen) = <S as ScreenOf>::screen_of(view) {
                            screen.set_open_select(None);
                            on_set(screen, index);
                        }
                        cx.notify();
                    });
                }
            }
        })
        .build(theme)
}

/// The selector's label row: `label.flex.items-center` with the `text-lg`
/// title and the `: ` suffix, beside the full-width select — the old
/// `LanguageSelector`/`ThemeSelector` label, shared by the settings page
/// and the setup wizard (ticket #039).
pub fn selector_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &'static str,
    select: Stateful<Div>,
) -> Div {
    let label: SharedString = format!(
        "{}: ",
        locales.t(language, key, &Values::new()).into_owned()
    )
    .into();
    div()
        .flex()
        .items_center()
        .child(
            div()
                .flex_shrink_0()
                .text_size(theme.typography.lg)
                .child(StyledText::new(label)),
        )
        // The old label's `w-full` select fills the row's remaining
        // width; the trigger's own `w-full` percentage does not resolve
        // inside the flex row, so grow it explicitly.
        .child(select.flex_1())
}

/// The appearance card's language selector: the old `LanguageSelector` —
/// the nine-language select over the language option labels.
pub fn language_select<S>(
    screen: &mut S,
    theme: &Theme,
    locales: &LocaleSet,
    id: &'static str,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div>
where
    S: ScreenOf + SettingsSurface,
{
    let labels: Vec<SharedString> = locales
        .language_option_labels()
        .map(|label| label.into_owned().into())
        .collect();
    let codes: Vec<String> = Language::ALL
        .iter()
        .map(|lang| lang.code().to_string())
        .collect();
    let current = screen.language().to_string();
    let selected = Language::ALL
        .iter()
        .position(|lang| lang.code() == current)
        .unwrap_or(0);
    select(
        screen,
        theme,
        id,
        labels,
        selected,
        OpenSelect::Language,
        move |screen, index| {
            if let Some(code) = codes.get(index) {
                screen.set_language(code.clone());
            }
        },
        cx,
    )
}

/// The theme selector's options — the old `ThemeSelector`'s three items.
pub const THEME_OPTIONS: [&str; 3] = ["system", "light", "dark"];

/// The appearance card's theme selector: the old `ThemeSelector` — the
/// same shape over the three theme modes.
pub fn theme_select<S>(
    screen: &mut S,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    id: &'static str,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div>
where
    S: ScreenOf + SettingsSurface,
{
    let labels: Vec<SharedString> = THEME_OPTIONS
        .iter()
        .map(|mode| {
            locales
                .t(language, &format!("settings:theme:{mode}"), &Values::new())
                .into_owned()
                .into()
        })
        .collect();
    let modes: Vec<String> = THEME_OPTIONS.iter().map(|mode| mode.to_string()).collect();
    let current = screen.theme().to_string();
    let selected = THEME_OPTIONS
        .iter()
        .position(|mode| *mode == current.as_str())
        .unwrap_or(0);
    select(
        screen,
        theme,
        id,
        labels,
        selected,
        OpenSelect::Theme,
        move |screen, index| {
            if let Some(mode) = modes.get(index) {
                screen.set_theme(mode.clone());
            }
        },
        cx,
    )
}

/// A disabled read-only input row (`Input disabled`); the element name is
/// `{name_prefix}-readonly-{value}`.
pub fn disabled_input(theme: &Theme, name_prefix: &str, value: &str) -> Stateful<Div> {
    let name: SharedString = format!("{name_prefix}-readonly-{value}").into();
    Input::new(name, value).disabled(true).build(theme)
}

/// The `FilePathRow`: the disabled value input, the Select button, and the
/// optional Open Location button (`open`; settings-page-only — the wizard's
/// rows never carry it and keep their own builder). The Select button's
/// element name is `{name_prefix}-pick-{kebab}`; `pad` carries the
/// settings page's button padding.
#[allow(clippy::too_many_arguments)]
pub fn file_path_row(
    name_prefix: &str,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    path: &str,
    not_found: Option<&str>,
    pick: Option<PickKind>,
    open: bool,
    pad: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();

    let mut row = div().flex().gap(spacing.sp_2).items_center();
    if path.is_empty() && not_found.is_some_and(|not_found| !not_found.is_empty()) {
        row = row.child(
            disabled_input(theme, name_prefix, not_found.unwrap_or_default())
                .flex_1()
                .text_color(theme.colors.destructive),
        );
    } else {
        row = row.child(disabled_input(theme, name_prefix, path).flex_1());
    }
    if let Some(kind) = pick {
        let mut button = Button::new(pick_name(name_prefix, kind), t("general:button:select"));
        if pad {
            button = button.px(spacing.sp_4, spacing.sp_3);
        }
        row = row.child(
            button
                .on_click(on_settings_click(&weak, move |screen, cx| {
                    screen.pick(kind);
                    cx.notify();
                }))
                .build(theme),
        );
    }
    if open {
        let path = path.to_string();
        let mut button = Button::new(
            format!("{name_prefix}-open-location"),
            t("general:button:open location"),
        );
        if pad {
            button = button.px(spacing.sp_4, spacing.sp_3);
        }
        row = row.child(
            button
                .on_click(on_settings_click(&weak, move |screen, cx| {
                    screen.open_location(path.clone(), true);
                    cx.notify();
                }))
                .build(theme),
        );
    }
    row
}

/// The pick buttons' stable element names.
fn pick_name(name_prefix: &str, kind: PickKind) -> String {
    let kebab = match kind {
        PickKind::UnityHub => "unity-hub",
        PickKind::ProjectDefaultPath => "project-default-path",
        PickKind::ProjectBackupPath => "project-backup-path",
        PickKind::Unity => "unity",
    };
    format!("{name_prefix}-pick-{kebab}")
}

/// A base-size description paragraph (`text-sm whitespace-normal`).
pub fn desc(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(theme.typography.sm)
        .line_height(theme.typography.line_sm())
        .whitespace_normal()
        .child(text.to_string())
}

/// A base-sm description paragraph over a markup-bearing locale string (the
/// old `tc()` over keys with `<br>`/`<code>`): styled runs, same paragraph
/// metrics as [`desc`].
pub fn desc_rich(theme: &Theme, locales: &LocaleSet, language: Language, key: &'static str) -> Div {
    let colors = &theme.colors;
    let style = crate::i18n::RichStyle {
        base_color: colors.foreground.into(),
        chip_background: colors.secondary.into(),
        chip_foreground: colors.secondary_foreground.into(),
        ..Default::default()
    };
    let (text, runs) = style.styled_parts(&locales.translate_rich(language, key, &Values::new()));
    div()
        .text_size(theme.typography.sm)
        .line_height(theme.typography.line_sm())
        .whitespace_normal()
        .child(gpui::StyledText::new(text).with_runs(runs))
}

/// The `WarningMessage` paragraph over a markup-bearing locale string;
/// `line_height` carries the settings page's `line_height(line_sm())` —
/// the wizard's paragraphs never carry it.
pub fn warning_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &'static str,
    line_height: bool,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let style = crate::i18n::RichStyle {
        base_color: colors.foreground.into(),
        chip_background: colors.secondary.into(),
        chip_foreground: colors.secondary_foreground.into(),
        ..Default::default()
    };
    let (text, runs) = style.styled_parts(&locales.translate_rich(language, key, &Values::new()));
    let mut paragraph = div().text_size(theme.typography.sm).whitespace_normal();
    if line_height {
        paragraph = paragraph.line_height(theme.typography.line_sm());
    }
    div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .child(
            div().flex_shrink_0().w(px(20.0)).h(px(20.0)).child(
                svg()
                    .data(&svg_bytes(Icon::CircleAlert, colors.warning))
                    .text_color(colors.warning)
                    .w_full()
                    .h_full(),
            ),
        )
        .child(paragraph.child(gpui::StyledText::new(text).with_runs(runs)))
}

/// A muted paragraph (`text-sm text-muted-foreground`).
pub fn muted_row(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(theme.typography.sm)
        .line_height(theme.typography.line_sm())
        .whitespace_normal()
        .text_color(theme.colors.muted_foreground)
        .child(text.to_string())
}

/// A base-size paragraph of rich text (the old `<p className=
/// "whitespace-normal">` around a `tc()` result).
pub fn rich_paragraph(theme: &Theme, rich: &crate::i18n::RichText) -> Div {
    let colors = &theme.colors;
    let style = crate::i18n::RichStyle {
        base_color: colors.foreground.into(),
        chip_background: colors.secondary.into(),
        chip_foreground: colors.secondary_foreground.into(),
        ..Default::default()
    };
    let (text, runs) = style.styled_parts(rich);
    div()
        .text_size(theme.typography.base)
        .whitespace_normal()
        .child(gpui::StyledText::new(text).with_runs(runs))
}

/// A checkbox row: the old `label flex items-center gap-2`, routed through
/// the screen's [`SettingsSurface::set_checkbox`].
pub fn checkbox_row<S>(
    theme: &Theme,
    name_prefix: &str,
    label: &str,
    field: CheckboxField,
    checked: bool,
    screen: &mut S,
    cx: &mut Context<ProjectsView>,
) -> Div
where
    S: ScreenOf + SettingsSurface,
{
    let spacing = &theme.spacing;
    let weak = cx.entity().downgrade();
    let name: SharedString = format!("{name_prefix}-checkbox-{field:?}").into();
    let handle = screen.checkbox_focus_handle(field, cx);
    let checkbox = Checkbox::new(name, checked)
        .focus_handle(&handle)
        .on_change(on_view_open_change(&weak, move |checked, view, cx| {
            if let Some(screen) = <S as ScreenOf>::screen_of(view) {
                screen.set_checkbox(field, checked);
            }
            cx.notify();
        }))
        .build(theme);
    div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .child(checkbox)
        .child(div().child(label.to_string()))
}

/// The backup formats in the old select's order.
pub const BACKUP_FORMATS: [&str; 4] = ["default", "zip-store", "zip-fast", "zip-best"];

/// The backup-format selector over [`BACKUP_FORMATS`].
pub fn backup_format_select<S>(
    screen: &mut S,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    id: &'static str,
    cx: &mut Context<ProjectsView>,
    current: &str,
) -> Stateful<Div>
where
    S: ScreenOf + SettingsSurface,
{
    let labels: Vec<SharedString> = BACKUP_FORMATS
        .iter()
        .map(|format| {
            locales
                .t(
                    language,
                    &format!("settings:backup:format:{format}"),
                    &Values::new(),
                )
                .into_owned()
                .into()
        })
        .collect();
    let selected = BACKUP_FORMATS
        .iter()
        .position(|format| *format == current)
        .unwrap_or(0);
    select(
        screen,
        theme,
        id,
        labels,
        selected,
        OpenSelect::BackupFormat,
        move |screen, index| {
            if let Some(format) = BACKUP_FORMATS.get(index) {
                screen.set_backup_format(format.to_string());
            }
        },
        cx,
    )
}
