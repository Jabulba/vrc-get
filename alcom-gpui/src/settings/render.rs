/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The settings page's render (ticket #016): the navbar card, the scroll
//! viewport, and the eleven cards in the old order
//! (`vrc-get-gui/app/_main/settings/index.tsx`), plus the two editor
//! dialogs' bodies.
//!
//! Layout contracts come from the old markup: headings are the browser's
//! heading sizes at inherited (normal) weight — Tailwind's preflight resets
//! heading weights and `globals.css` re-enables only the sizes — the cards
//! are `p-4` with `flex flex-col gap-2`/`gap-4` sections, and the selects'
//! options follow the shared parts in `common-setting-parts.tsx`.

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, Rgba, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, div, px, rgb, svg,
};

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::search_field::FocusedFieldElement;
use crate::projects::table::{ColumnBox, measure};
use crate::projects_view::ProjectsView;
use crate::settings::{
    HUB_ACCESS_METHODS, SettingsDialog, SettingsScreen, displayed_unity_arguments,
    libxml2_action_options,
};
use crate::settings_surface::render::{
    backup_format_select, checkbox_row, desc, desc_rich, disabled_input, file_path_row,
    language_select, muted_row, rich_paragraph, select, selector_row, theme_select, warning_row,
};
use crate::settings_surface::{
    CheckboxField, OpenSelect, PickKind, SettingsSurface, backup_path_warning_keys,
    project_path_warning_keys, sync_mode_warning_keys,
};
use crate::theme::Theme;
use crate::view_actions::{on_settings_click, on_view_action, on_view_click};
use crate::widgets::button::{Button, ButtonSize, ButtonVariant};
use crate::widgets::dialog::Dialog;
use crate::widgets::form::Card;
use crate::widgets::input::Input;
use crate::widgets::reorder::reorder_icon_button;

/// The `HNavBar` card: `rounded-xl border bg-card shadow-xs px-2 py-2`
/// holding the bold title — the settings page's nav bar carries no back
/// button and no trailing controls.
pub fn navbar_card(theme: &Theme, locales: &LocaleSet, language: Language) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let title = div()
        .h(spacing.h_9)
        .px(spacing.sp_3)
        .flex()
        .items_center()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(theme.typography.base)
                .child(locales.t(language, "settings", &Values::new()).into_owned()),
        );
    div()
        .w_full()
        .flex_shrink_0()
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .shadow(vec![crate::widgets::tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        // The old `HNavBar` Card: `px-2 py-2 compact:p-1`
        // (components/layout.tsx:48-50).
        .p(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .child(div().flex().items_center().gap(spacing.sp_2).child(title))
}

/// The scroll viewport: the old `ScrollArea` with
/// `viewportClassName="rounded-xl shadow-xl h-full"` over the
/// `main flex flex-col gap-2` column. The `shadow-xl` geometry (two
/// `rgb(0 0 0 / 0.1)` shadows) has no token; the sidebar card carries the
/// same geometry for `shadow-xl shadow-primary/5`.
pub fn body(
    window: &mut Window,
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let height = window.viewport_size().height.as_f32();

    let content: Div = match screen.load.data() {
        None => match screen.load.is_loading() {
            true => crate::widgets::loading_card(
                theme,
                &locales.t(language, "general:loading...", &Values::new()),
            ),
            false => error_card(theme, screen.load_error()),
        },
        Some(_) => div()
            .flex()
            .flex_col()
            .gap(spacing.sp_2)
            .flex_shrink_0()
            .flex_grow(1.0)
            .child(unity_hub_path_card(screen, theme, locales, language, cx))
            .child(unity_installations_card(
                window, screen, theme, locales, language, height, cx,
            ))
            .child(unity_launch_card(
                window, screen, theme, locales, language, cx,
            ))
            .child(default_project_path_card(
                screen, theme, locales, language, cx,
            ))
            .child(backup_card(screen, theme, locales, language, cx))
            .child(packages_card(screen, theme, locales, language, cx))
            .child(appearance_card(screen, theme, locales, language, cx))
            .child(experimental_features_card(
                screen, theme, locales, language, cx,
            ))
            .child(files_and_folders_card(screen, theme, locales, language, cx))
            .child(alcom_card(screen, theme, locales, language, cx))
            .child(system_information_card(screen, theme, locales, language)),
    };

    scroll_viewport(theme, content)
}

/// The old `ScrollPageContainer`'s viewport: the `rounded-xl shadow-xl
/// h-full` scroll area over the page column.
pub fn scroll_viewport(theme: &Theme, content: Div) -> Div {
    let colors = &theme.colors;
    let shadow = |offset: f32, blur: f32, spread: f32| gpui::BoxShadow {
        color: colors.derived_default_shadow.into(),
        offset: gpui::point(px(0.0), px(offset)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    };
    div().flex().flex_1().overflow_hidden().w_full().child(
        div()
            .w_full()
            .h_full()
            .id("alcom-settings-scroll")
            .overflow_y_scroll()
            .rounded(theme.radii.lg)
            .shadow(vec![shadow(20.0, 25.0, -5.0), shadow(8.0, 10.0, -6.0)])
            .child(content),
    )
}

/// The failed-load card: the load error's message as base-size text.
fn error_card(theme: &Theme, message: &str) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    div()
        .w_full()
        .p(spacing.sp_4)
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .overflow_hidden()
        .child(
            div()
                .text_size(theme.typography.base)
                .child(message.to_string()),
        )
}

/// The `UnityHubPathCard`: the hub path row with its Select button.
fn unity_hub_path_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let hub = screen
        .load
        .data()
        .map(|data| data.unity_hub.clone())
        .unwrap_or_default();
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(theme.spacing.sp_2)
                        .text_size(theme.typography.xl)
                        .line_height(theme.typography.line_xl())
                        .child(t("settings:unity hub path")),
                )
                .child(file_path_row(
                    "alcom-settings",
                    theme,
                    locales,
                    language,
                    &hub,
                    Some("Unity Hub Not Found"),
                    Some(PickKind::UnityHub),
                    false,
                    true,
                    cx,
                )),
        )
        .build(theme)
}

/// The installations table's columns: the old `table-auto w-full` sizing —
/// every column takes its max content (the `<th>` label or the widest cell
/// plus the `p-2.5` padding) and the three share the table's leftover in
/// proportion to those maxes.
#[derive(Clone, Copy)]
struct UnityWidths {
    version: Pixels,
    path: Pixels,
    source: Pixels,
}

/// The installations table's column widths over the rendered paths.
fn unity_widths(
    window: &Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    unity_paths: &[(String, String, bool)],
) -> UnityWidths {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let base = theme.typography.base;
    let spacing = &theme.spacing;
    // The cells' and the header's `p-2.5` (10px a side).
    let pad = spacing.sp_2_5.as_f32() * 2.0;
    let label = px(base.as_f32() * 0.8);
    let mut version = pad
        + measure(
            window,
            &t("general:unity version"),
            label,
            FontWeight::NORMAL,
        )
        .as_f32();
    let mut path =
        pad + measure(window, &t("settings:unity:path"), label, FontWeight::NORMAL).as_f32();
    let mut source =
        pad + measure(window, &t("general:source"), label, FontWeight::NORMAL).as_f32();
    for (path_text, version_text, from_hub) in unity_paths {
        version =
            version.max(pad + measure(window, version_text, base, FontWeight::NORMAL).as_f32());
        path = path.max(pad + measure(window, path_text, base, FontWeight::NORMAL).as_f32());
        source = source.max(
            pad + measure(
                window,
                &t(if *from_hub {
                    "settings:unity:source:unity hub"
                } else {
                    "settings:unity:source:manual"
                }),
                base,
                FontWeight::NORMAL,
            )
            .as_f32(),
        );
    }
    UnityWidths {
        version: px(version),
        path: px(path),
        source: px(source),
    }
}

/// The `UnityInstallationsCard`: the header row with the reload and add
/// buttons, the installation table, and the access-method section.
fn unity_installations_card(
    window: &mut Window,
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    height: f32,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let updating = screen.updating_unity_paths();
    let data = screen.load.data();
    let unity_paths: Vec<(String, String, bool)> = data
        .map(|data| data.unity_paths.clone())
        .unwrap_or_default();
    let method = data
        .map(|data| data.unity_hub_access_method)
        .unwrap_or_default();
    let unity_cli = data.and_then(|data| data.unity_cli.clone());

    // The old `table-auto` column widths: the three columns share the
    // leftover in proportion to their max content.
    let widths = unity_widths(window, theme, locales, language, &unity_paths);

    // The header: the growing title, the spinner while updating, and the
    // two buttons.
    let mut header = div().flex().items_center().child(
        div().flex_1().flex().items_center().child(
            div()
                .text_size(theme.typography.xl)
                .child(t("settings:unity installations")),
        ),
    );
    if updating {
        header = header.child(
            div().m(spacing.sp_1).flex().items_center().child(
                div().w(px(20.0)).h(px(20.0)).child(
                    svg()
                        .data(&svg_bytes(Icon::RefreshCw, colors.accent_foreground))
                        .text_color(colors.accent_foreground)
                        .w_full()
                        .h_full(),
                ),
            ),
        );
    }
    let weak = cx.entity().downgrade();
    let reload = Button::new(
        "alcom-settings-reload-unity",
        t("settings:button:reload unity from unity hub"),
    )
    .size(ButtonSize::Sm)
    .disabled(updating)
    .on_click(on_settings_click(&weak, |screen, cx| {
        screen.reload_unity_from_hub();
        cx.notify();
    }))
    .build(theme);
    let add = Button::new("alcom-settings-add-unity", t("settings:button:add unity"))
        .size(ButtonSize::Sm)
        .disabled(updating)
        .on_click(on_settings_click(&weak, |screen, cx| {
            screen.pick(PickKind::Unity);
            cx.notify();
        }))
        .build(theme);
    header = header
        .child(div().m(spacing.sp_1).child(reload))
        .child(div().m(spacing.sp_1).child(add));

    // The installation table: `min-h-[20vh]`, the sticky secondary header
    // with the primary rule, the zebra rows.
    let header_cell = |key: &'static str, column: ColumnBox| {
        column
            .apply(
                div()
                    .p(spacing.sp_2_5)
                    .border_b(spacing.h_px)
                    .border_color(colors.primary)
                    .bg(colors.secondary)
                    .text_color(colors.secondary_foreground),
            )
            .child(
                div()
                    .text_size(px(theme.typography.base.as_f32() * 0.8))
                    // The old `th` measures 45px at parity: `p-2.5`
                    // (20) + a 24px line + the 1px primary rule; gpui
                    // truncates fractional line boxes where the old
                    // rows round up.
                    .line_height(px(24.0))
                    .child(t(key)),
            )
    };
    let thead = div()
        .flex()
        .w_full()
        .child(header_cell(
            "general:unity version",
            ColumnBox::Share(widths.version),
        ))
        .child(header_cell(
            "settings:unity:path",
            ColumnBox::Share(widths.path),
        ))
        .child(header_cell(
            "general:source",
            ColumnBox::Share(widths.source),
        ));
    let mut tbody = div();
    for (index, (path, version, from_hub)) in unity_paths.iter().enumerate() {
        let mut row = div().flex().w_full();
        if index % 2 == 1 {
            // The old `even:bg-secondary/30`: 0-based even rows.
            row = row.bg(colors.secondary.opacity(theme.effects.zebra_row_bg_alpha));
        }
        row = row
            .child(cell(theme, version, ColumnBox::Share(widths.version)))
            .child(cell(theme, path, ColumnBox::Share(widths.path)))
            .child(cell(
                theme,
                &t(if *from_hub {
                    "settings:unity:source:unity hub"
                } else {
                    "settings:unity:source:manual"
                }),
                ColumnBox::Share(widths.source),
            ));
        tbody = tbody.child(row);
    }
    let table = Card::new()
        .padding(px(0.0))
        .child(div().overflow_hidden().child(thead).child(tbody))
        .build(theme)
        .min_h(px(height * 0.2));

    // The access-method section.
    let options: Vec<SharedString> = HUB_ACCESS_METHODS
        .iter()
        .map(|method| {
            locales
                .t(
                    language,
                    match method {
                        alcom_core::config::UnityHubAccessMethod::ReadConfig => {
                            "settings:unity hub access method:read config"
                        }
                        alcom_core::config::UnityHubAccessMethod::CallHub => {
                            "settings:unity hub access method:call hub"
                        }
                        alcom_core::config::UnityHubAccessMethod::CallCli => {
                            "settings:unity hub access method:call cli"
                        }
                    },
                    &Values::new(),
                )
                .into_owned()
                .into()
        })
        .collect();
    let selected = HUB_ACCESS_METHODS
        .iter()
        .position(|candidate| *candidate == method)
        .unwrap_or(0);
    let select = select(
        screen,
        theme,
        "alcom-settings-unity-hub-access-method",
        options,
        selected,
        OpenSelect::UnityHubAccessMethod,
        |screen, index| {
            if let Some(method) = HUB_ACCESS_METHODS.get(index) {
                screen.set_unity_hub_access_method(*method);
            }
        },
        cx,
    );

    let mut section = div()
        .text_size(theme.typography.base)
        .child(
            div()
                .text_size(theme.typography.lg)
                .line_height(theme.typography.line_lg())
                .child(t("settings:unity hub access method")),
        )
        .child(desc(
            theme,
            t("settings:unity hub access method description"),
        ))
        .child(select)
        .child(div().mb(spacing.sp_2));
    if method == alcom_core::config::UnityHubAccessMethod::CallHub {
        section = section.child(warning_row(
            theme,
            locales,
            language,
            "settings:unity hub access method:warning:call hub",
            true,
        ));
    }
    if method == alcom_core::config::UnityHubAccessMethod::CallCli {
        section = section
            .child(warning_row(
                theme,
                locales,
                language,
                "settings:unity hub access method:warning:call cli",
                true,
            ))
            .child(
                div()
                    .mt(spacing.sp_2)
                    .text_size(theme.typography.lg)
                    .line_height(theme.typography.line_lg())
                    .child(t("settings:unity cli path")),
            )
            .child(file_path_row(
                "alcom-settings",
                theme,
                locales,
                language,
                unity_cli.as_deref().unwrap_or(""),
                Some(t("settings:unity cli not found").as_str()),
                None,
                false,
                true,
                cx,
            ));
    }

    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_2)
                .child(header)
                .child(table)
                .child(section),
        )
        .build(theme)
}

/// A table cell: the old `td p-2.5`.
fn cell(theme: &Theme, text: &str, column: ColumnBox) -> Div {
    column
        .apply(
            div()
                .p(theme.spacing.sp_2_5)
                .text_size(theme.typography.base)
                // The old `td` row measures 44.5px at parity: `p-2.5` (20) +
                // a 24.5px line, giving the 44.5px row pitch.
                .line_height(px(24.5)),
        )
        .child(text.to_string())
}

/// The `UnityLaunchCard`: the launch arguments, the environment variables,
/// and the Linux-only libxml2 section.
fn unity_launch_card(
    _window: &mut Window,
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let data = screen.load.data();
    let configured = data.and_then(|data| data.default_unity_arguments.clone());
    let args = displayed_unity_arguments(
        configured.as_deref(),
        &screen.global().default_unity_arguments,
    );
    let env: Vec<(String, String)> = data
        .map(|data| {
            data.unity_environment_variables
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();

    let weak = cx.entity().downgrade();
    let edit_args = Button::new("alcom-settings-edit-unity-args", t("general:button:edit"))
        .size(ButtonSize::Sm)
        .on_click(on_settings_click(&weak, |screen, cx| {
            screen.open_launch_arguments_dialog();
            cx.notify();
        }))
        .build(theme);
    let edit_env = Button::new("alcom-settings-edit-env", t("general:button:edit"))
        .size(ButtonSize::Sm)
        .on_click(on_settings_click(&weak, |screen, cx| {
            screen.open_environment_variables_dialog();
            cx.notify();
        }))
        .build(theme);

    let mut args_section = div();
    if args.is_empty() {
        args_section =
            args_section.child(muted_row(theme, t("projects:empty command line arguments")));
    } else {
        for arg in args {
            args_section =
                args_section.child(disabled_input(theme, "alcom-settings", arg).w_full());
        }
    }

    let mut env_section = div();
    if env.is_empty() {
        env_section = env_section.child(muted_row(theme, t("settings:no environment variables")));
    } else {
        for (name, value) in &env {
            env_section = env_section.child(env_pair(theme, name, value));
        }
    }

    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .line_height(theme.typography.line_xl())
                        .child(t("settings:launching unity")),
                )
                .child(
                    div()
                        .mt(spacing.sp_2)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div().flex_1().child(
                                        div()
                                            .text_size(theme.typography.lg)
                                            .line_height(theme.typography.line_lg())
                                            .child(t("settings:default unity arguments")),
                                    ),
                                )
                                .child(div().m(spacing.sp_1).child(edit_args)),
                        )
                        .child(desc(
                            theme,
                            t("settings:default unity arguments description"),
                        ))
                        .child(args_section),
                )
                .child(
                    div()
                        .mt(spacing.sp_2)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div().flex_1().child(
                                        div()
                                            .text_size(theme.typography.lg)
                                            .line_height(theme.typography.line_lg())
                                            .child(t("settings:unity environment variables")),
                                    ),
                                )
                                .child(div().m(spacing.sp_1).child(edit_env)),
                        )
                        .child(desc(
                            theme,
                            t("settings:unity environment variables description"),
                        ))
                        .child(env_section),
                )
                .child(libxml2_section(screen, theme, locales, language, cx)),
        )
        .build(theme)
}

/// The Linux-only libxml2 missing-action section.
fn libxml2_section(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    if !screen.is_linux() {
        return div().hidden();
    }
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let current = screen
        .load
        .data()
        .map(|data| data.libxml2_missing_action)
        .unwrap_or_default();
    let bundled = screen
        .load
        .data()
        .map(|data| data.libxml2_bundled_available)
        .unwrap_or(false);
    let options = libxml2_action_options(current, bundled);
    let labels: Vec<SharedString> = options
        .iter()
        .map(|action| {
            locales
                .t(
                    language,
                    match action {
                        alcom_core::config::Libxml2MissingAction::Ask => {
                            "settings:libxml2 missing action:ask"
                        }
                        alcom_core::config::Libxml2MissingAction::UseBundled => {
                            "settings:libxml2 missing action:use bundled"
                        }
                        alcom_core::config::Libxml2MissingAction::Ignore => {
                            "settings:libxml2 missing action:ignore"
                        }
                    },
                    &Values::new(),
                )
                .into_owned()
                .into()
        })
        .collect();
    let selected = options
        .iter()
        .position(|action| *action == current)
        .unwrap_or(0);
    let select = select(
        screen,
        theme,
        "alcom-settings-libxml2",
        labels,
        selected,
        OpenSelect::Libxml2MissingAction,
        |screen, index| {
            if let Some(data) = screen.load.data() {
                let options = libxml2_action_options(
                    data.libxml2_missing_action,
                    data.libxml2_bundled_available,
                );
                if let Some(action) = options.get(index) {
                    screen.set_libxml2_missing_action(*action);
                }
            }
        },
        cx,
    );
    div()
        .mt(theme.spacing.sp_2)
        .text_size(theme.typography.base)
        .child(
            div()
                .text_size(theme.typography.lg)
                .line_height(theme.typography.line_lg())
                .child(t("settings:libxml2 missing action")),
        )
        .child(desc_rich(
            theme,
            locales,
            language,
            "settings:libxml2 missing action description",
        ))
        .child(select)
}

/// The `DefaultProjectPathCard`.
fn default_project_path_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let data = screen.load.data();
    let path = data
        .map(|data| data.default_project_path.clone())
        .unwrap_or_default();
    let global = screen.global();
    let is_windows = global.os_type == "WindowsNT";
    let warnings = project_path_warning_keys(&path, is_windows, &global.app_data);

    let mut section = div().mt(theme.spacing.sp_2);
    for key in warnings {
        section = section.child(warning_row(theme, locales, language, key, true));
    }

    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:project management")),
                )
                .child(
                    div()
                        .text_size(theme.typography.lg)
                        .child(t("settings:default project path")),
                )
                .child(desc(theme, t("settings:default project path description")))
                .child(file_path_row(
                    "alcom-settings",
                    theme,
                    locales,
                    language,
                    &path,
                    None,
                    Some(PickKind::ProjectDefaultPath),
                    true,
                    true,
                    cx,
                ))
                .child(section)
                .child(
                    div()
                        .mt(theme.spacing.sp_2)
                        .text_size(theme.typography.lg)
                        .child(t("settings:projects:sync-mode")),
                )
                .child(desc_rich(
                    theme,
                    locales,
                    language,
                    "settings:projects:sync-mode:description",
                ))
                .child(sync_mode_select(screen, theme, locales, language, cx))
                .child(div().mb(theme.spacing.sp_2))
                .child(sync_mode_warnings(screen, theme, locales, language)),
        )
        .build(theme)
}

/// The sync-mode selector and its warnings.
fn sync_mode_select(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    use alcom_core::operations::settings::TauriSyncWithLitedbMode;
    let modes = [
        TauriSyncWithLitedbMode::ProjectsUnion,
        TauriSyncWithLitedbMode::AskForUser,
        TauriSyncWithLitedbMode::TrustLitedb,
    ];
    let current = screen
        .load
        .data()
        .map(|data| data.project_list_sync_mode)
        .unwrap_or(TauriSyncWithLitedbMode::ProjectsUnion);
    let labels: Vec<SharedString> = modes
        .iter()
        .map(|mode| {
            locales
                .t(
                    language,
                    match mode {
                        TauriSyncWithLitedbMode::ProjectsUnion => {
                            "settings:projects:sync-mode:ProjectsUnion"
                        }
                        TauriSyncWithLitedbMode::AskForUser => {
                            "settings:projects:sync-mode:AskForUser"
                        }
                        TauriSyncWithLitedbMode::TrustLitedb => {
                            "settings:projects:sync-mode:TrustLitedb"
                        }
                    },
                    &Values::new(),
                )
                .into_owned()
                .into()
        })
        .collect();
    let selected = modes.iter().position(|mode| *mode == current).unwrap_or(0);
    select(
        screen,
        theme,
        "alcom-settings-sync-mode",
        labels,
        selected,
        OpenSelect::ProjectSyncMode,
        move |screen, index| {
            if let Some(mode) = modes.get(index) {
                screen.set_project_list_sync_mode(*mode);
            }
        },
        cx,
    )
}

/// The sync-mode warnings.
fn sync_mode_warnings(
    screen: &SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
) -> Div {
    let mut section = div().flex().flex_col().gap(theme.spacing.sp_1);
    if let Some(data) = screen.load.data() {
        for key in sync_mode_warning_keys(data.project_list_sync_mode) {
            section = section.child(warning_row(theme, locales, language, key, true));
        }
    }
    section
}

/// The `BackupCard`.
fn backup_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let data = screen.load.data();
    let path = data
        .map(|data| data.project_backup_path.clone())
        .unwrap_or_default();
    let backup_format = data
        .map(|data| data.backup_format.clone())
        .unwrap_or_default();
    let global = screen.global();
    let warnings = backup_path_warning_keys(&path, global.os_type == "WindowsNT", &global.app_data);

    let mut warnings_section = div().flex().flex_col().gap(spacing.sp_1);
    for key in warnings {
        warnings_section = warnings_section.child(warning_row(theme, locales, language, key, true));
    }

    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_4)
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("projects:backup")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mt(spacing.sp_2)
                                .text_size(theme.typography.lg)
                                .child(t("settings:backup:path")),
                        )
                        .child(desc(theme, t("settings:backup:path description")))
                        .child(file_path_row(
                            "alcom-settings",
                            theme,
                            locales,
                            language,
                            &path,
                            None,
                            Some(PickKind::ProjectBackupPath),
                            true,
                            true,
                            cx,
                        ))
                        .child(warnings_section),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mt(spacing.sp_2)
                                .text_size(theme.typography.lg)
                                .child(t("settings:backup:format")),
                        )
                        .child(desc_rich(
                            theme,
                            locales,
                            language,
                            "settings:backup:format description",
                        ))
                        .child(backup_format_select(
                            screen,
                            theme,
                            locales,
                            language,
                            "alcom-settings-backup-format",
                            cx,
                            &backup_format,
                        )),
                )
                .child(div().flex().flex_col().child(checkbox_row(
                    theme,
                    "alcom-settings",
                    &t("settings:exclude vpm packages from backup"),
                    CheckboxField::ExcludeVpmPackagesFromBackup,
                    false,
                    screen,
                    cx,
                ))),
        )
        .build(theme)
}

/// The `PackagesCard`.
fn packages_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();
    let clear = Button::new(
        "alcom-settings-clear-cache",
        t("settings:clear package cache"),
    )
    .on_click(on_settings_click(&weak, |screen, cx| {
        screen.clear_package_cache();
        cx.notify();
    }))
    .build(theme);
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_4)
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:packages")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(spacing.sp_2)
                        .child(clear),
                )
                .child(
                    div()
                        .child(checkbox_row(
                            theme,
                            "alcom-settings",
                            &t("settings:show prerelease"),
                            CheckboxField::ShowPrerelease,
                            false,
                            screen,
                            cx,
                        ))
                        .child(desc_rich(
                            theme,
                            locales,
                            language,
                            "settings:show prerelease description",
                        )),
                ),
        )
        .build(theme)
}

/// The `AppearanceCard`.
fn appearance_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_2)
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:appearance")),
                )
                .child(selector_row(
                    theme,
                    locales,
                    language,
                    "settings:language",
                    language_select(screen, theme, locales, "alcom-settings-language", cx),
                ))
                .child(selector_row(
                    theme,
                    locales,
                    language,
                    "settings:theme",
                    theme_select(screen, theme, locales, language, "alcom-settings-theme", cx),
                ))
                .child(
                    div()
                        .child(checkbox_row(
                            theme,
                            "alcom-settings",
                            &t("settings:gui animation"),
                            CheckboxField::GuiAnimation,
                            screen.load.data().map(|d| d.gui_animation).unwrap_or(true),
                            screen,
                            cx,
                        ))
                        .child(desc(theme, t("settings:gui animation description"))),
                )
                .child(
                    div()
                        .child(checkbox_row(
                            theme,
                            "alcom-settings",
                            &t("settings:gui compact"),
                            CheckboxField::GuiCompact,
                            screen.load.data().map(|d| d.gui_compact).unwrap_or(false),
                            screen,
                            cx,
                        ))
                        .child(desc(theme, t("settings:gui compact description"))),
                ),
        )
        .build(theme)
}

/// The `ExperimentalFeaturesCard`.
fn experimental_features_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let data = screen.load.data();
    let disable_official = data
        .map(|data| !data.use_official_repository)
        .unwrap_or(false);
    let disable_curated = data
        .map(|data| !data.use_curated_repository)
        .unwrap_or(false);
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:experimental features")),
                )
                .child(
                    div()
                        .mt(spacing.sp_2)
                        .text_size(theme.typography.base)
                        .child(t("settings:experimental features description")),
                )
                .child(
                    div()
                        .mt(spacing.sp_4)
                        .flex()
                        .flex_col()
                        .gap(spacing.sp_2)
                        .child(
                            div()
                                .text_size(theme.typography.lg)
                                .child(t("settings:packages")),
                        )
                        .child(checkbox_row(
                            theme,
                            "alcom-settings",
                            &t("settings:disable official repository"),
                            CheckboxField::DisableOfficialRepository,
                            disable_official,
                            screen,
                            cx,
                        ))
                        .child(checkbox_row(
                            theme,
                            "alcom-settings",
                            &t("settings:disable curated repository"),
                            CheckboxField::DisableCuratedRepository,
                            disable_curated,
                            screen,
                            cx,
                        )),
                ),
        )
        .build(theme)
}

/// The `FilesAndFoldersCard`.
fn files_and_folders_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let home = screen.global().vpm_home_folder.clone();
    let button = |name: &'static str, label: String, sub: &'static str, create: bool| {
        let home = home.clone();
        let weak = cx.entity().downgrade();
        Button::new(name, label)
            .on_click(on_settings_click(&weak, move |screen, cx| {
                screen.open_location(format!("{home}/{sub}"), create);
                cx.notify();
            }))
            .build(theme)
    };
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:files and directories")),
                )
                .child(
                    div()
                        .mt(spacing.sp_2)
                        .text_size(theme.typography.base)
                        .child(t("settings:files and directories:description")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(spacing.sp_2)
                        .child(button(
                            "alcom-settings-open-settings-json",
                            t("settings:button:open settings.json"),
                            "settings.json",
                            false,
                        ))
                        .child(button(
                            "alcom-settings-open-gui-config",
                            t("settings:button:open gui config.json"),
                            "vrc-get/gui-config.json",
                            false,
                        ))
                        .child(button(
                            "alcom-settings-open-logs",
                            t("settings:button:open logs"),
                            "vrc-get/gui-logs",
                            false,
                        ))
                        .child(button(
                            "alcom-settings-open-templates",
                            t("settings:button:open vcc templates"),
                            "Templates",
                            true,
                        )),
                ),
        )
        .build(theme)
}

/// The `AlcomCard`.
fn alcom_card(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let global = screen.global().clone();
    let data = screen.load.data();
    let beta = data
        .map(|data| data.release_channel == "beta")
        .unwrap_or(false);
    let use_vcc = data
        .map(|data| data.use_alcom_for_vcc_protocol)
        .unwrap_or(false);

    let weak = cx.entity().downgrade();
    let weak_licenses = weak.clone();
    // Both clicks target root-entity methods, not a screen: the view-level
    // click core hands the action the whole root entity.
    let check_update = Button::new("alcom-settings-check-update", t("settings:check update"))
        .on_click(on_view_click(&weak, |view, _, cx| {
            view.check_for_update(cx)
        }))
        .build(theme);
    let open_issue = Button::new("alcom-settings-open-issue", t("settings:button:open issue"))
        .on_click(on_view_click(&weak, |view, _, _| view.report_issue()))
        .build(theme);

    let mut card = div()
        .flex()
        .flex_col()
        .gap(spacing.sp_4)
        .child(div().text_size(theme.typography.xl).child("ALCOM"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(spacing.sp_2)
                .children(global.check_for_updates.then_some(check_update))
                .child(open_issue),
        );
    if global.check_for_updates {
        card = card.child(
            div()
                .child(checkbox_row(
                    theme,
                    "alcom-settings",
                    &t("settings:receive beta updates"),
                    CheckboxField::BetaUpdates,
                    beta,
                    screen,
                    cx,
                ))
                .child(desc(theme, t("settings:beta updates description"))),
        );
    }
    if global.should_install_deep_link {
        let label = if global.registers_alcom_scheme {
            t("settings:register vcc and alcom scheme handlers")
        } else {
            t("settings:use alcom for vcc scheme")
        };
        let weak = cx.entity().downgrade();
        let register = Button::new(
            "alcom-settings-register-vcc",
            t("settings:register vcc scheme now"),
        )
        .disabled(!use_vcc)
        .on_click(on_settings_click(&weak, |screen, cx| {
            screen.register_vcc_scheme_now();
            cx.notify();
        }))
        .build(theme);
        let description = if global.registers_alcom_scheme {
            locales.translate_rich(
                language,
                "settings:register vcc and alcom scheme handlers description",
                &Values::new(),
            )
        } else {
            // The old `tc([...])` renders both keys' translations one after
            // the other; the second key is missing from every locale, so
            // i18next's key-miss parity renders the key itself.
            let first = locales.translate_rich(
                language,
                "settings:use vcc scheme description",
                &Values::new(),
            );
            let second =
                locales.translate_rich(language, "settings:vcc scheme description", &Values::new());
            crate::i18n::RichText::new(
                first
                    .nodes()
                    .iter()
                    .chain(second.nodes().iter())
                    .cloned()
                    .collect(),
            )
        };
        card = card
            .child(div().child(checkbox_row(
                theme,
                "alcom-settings",
                &label,
                CheckboxField::UseAlcomForVccProtocol,
                use_vcc,
                screen,
                cx,
            )))
            .child(div().my(spacing.sp_1).child(register))
            .child(rich_paragraph(theme, &description));
    }
    // The licenses link paragraph: the old `tc("settings:licenses
    // description")` with its `<l>` link component.
    card = card.child(licenses_paragraph(theme, locales, language, &weak_licenses));

    settings_card(theme).child(card).build(theme)
}

/// The `SystemInformationCard`.
fn system_information_card(
    screen: &SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let global = screen.global();
    let row = |key: &'static str, value: String| {
        div()
            .child(div().text_size(theme.typography.base).child(t(key)))
            .child(
                div()
                    .text_size(theme.typography.base)
                    .opacity(0.5)
                    .mb(spacing.sp_2)
                    .child(value),
            )
    };
    settings_card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_4)
                .child(
                    div()
                        .text_size(theme.typography.xl)
                        .child(t("settings:system information")),
                )
                .child(
                    div()
                        .child(row("settings:os", global.os_info.clone()))
                        .child(row("settings:architecture", global.arch.clone()))
                        .child(row(
                            "settings:webview version",
                            global.webview_version.clone(),
                        ))
                        .child(row("settings:alcom version", global.version.clone()))
                        .child(row(
                            "settings:alcom commit hash",
                            global.commit_hash.clone().unwrap_or_default(),
                        )),
                ),
        )
        .build(theme)
}

/// The settings card shell: the old `SettingsCard` `p-4 compact:p-3`
/// (settings/index.tsx:160).
pub fn settings_card(theme: &Theme) -> Card {
    Card::new().padding(if theme.compact {
        theme.spacing.sp_3
    } else {
        theme.spacing.sp_4
    })
}

/// The old env row: a `w-1/3` name input beside a `flex-1` value input
/// inside a `flex gap-1` row.
fn env_pair(theme: &Theme, name: &str, value: &str) -> Div {
    let spacing = &theme.spacing;
    div()
        .flex()
        .gap(spacing.sp_1)
        .child(disabled_input(theme, "alcom-settings", name).w(gpui::relative(1.0 / 3.0)))
        .child(disabled_input(theme, "alcom-settings", value).flex_1())
}

/// The two editor dialogs (the old `openSingleDialog` bodies): the
/// launch-arguments editor and the environment-variables editor. The open
/// state lives on the screen; the callbacks drive its mutations.
pub fn dialogs(
    window: &mut Window,
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Option<Stateful<Div>> {
    let is_launch = matches!(screen.dialog, Some(SettingsDialog::LaunchArguments(_)));
    let is_env = matches!(screen.dialog, Some(SettingsDialog::EnvironmentVariables(_)));
    if !is_launch && !is_env {
        return None;
    }
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let spacing = &theme.spacing;
    let error_key = match &screen.dialog {
        Some(SettingsDialog::LaunchArguments(dialog)) => dialog.error_key(),
        Some(SettingsDialog::EnvironmentVariables(dialog)) => dialog.error_key(),
        _ => None,
    };

    let content = if is_launch {
        launch_arguments_content(screen, theme, locales, language, cx)
    } else {
        environment_variables_content(screen, theme, locales, language, cx)
    };

    let weak = cx.entity().downgrade();
    let cancel = Button::new("alcom-settings-dialog-cancel", t("general:button:cancel"))
        .variant(ButtonVariant::Destructive)
        .on_click(on_settings_click(&weak, |screen, cx| {
            screen.close_dialog();
            cx.notify();
        }))
        .build(theme);
    let save = Button::new("alcom-settings-dialog-save", t("general:button:save"))
        .disabled(error_key.is_some())
        .on_click(on_settings_click(&weak, move |screen, cx| {
            if is_launch {
                screen.save_launch_arguments();
            } else {
                screen.save_environment_variables();
            }
            cx.notify();
        }))
        .build(theme);
    let footer = div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(spacing.sp_2)
        .child(cancel)
        .child(save);

    // The old `max-h-[50dvh]` scroll body; the kit's `max_height` gives the
    // panel the same overflow.
    let max_height = px((window.viewport_size().height.as_f32() * 0.5).max(0.0));
    Dialog::new(
        if is_launch {
            "alcom-settings-launch-arguments"
        } else {
            "alcom-settings-environment-variables"
        },
        if is_launch {
            t("settings:dialog:default launch arguments")
        } else {
            t("settings:unity environment variables")
        },
    )
    .open(true)
    .max_height(max_height)
    .on_close(on_view_action(&weak, |view, cx| {
        if let Some(screen) = view.settings.as_mut() {
            screen.close_dialog();
            cx.notify();
        }
    }))
    .content(content.child(footer))
    .build(theme)
}

/// One editable launch-argument row: the full-width input plus the old
/// `ReorderableList` buttons — `CirclePlus` inserts an empty argument
/// after, `CircleMinus` removes, the arrows swap (the #029 project
/// launch-options row's layout, operating on the settings dialog). The
/// add/remove icons carry the old UI's raw CSS colors
/// (`color={"green"}` / `color={"red"}`, `ReorderableList.tsx`) — the
/// old UI does not tokenize them, so neither does this row.
#[allow(clippy::too_many_arguments)]
fn launch_arg_row(
    theme: &Theme,
    index: usize,
    value: &str,
    field: Option<&FocusHandle>,
    len: usize,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let green = rgb(0x008000);
    let red = rgb(0xff0000);

    let input = Input::new(
        SharedString::from(format!("alcom-settings-launch-arg-{index}")),
        value.to_string(),
    );
    let input = match field {
        Some(handle) => FocusedFieldElement::new(
            handle.clone(),
            cx.entity().clone(),
            input.focus_handle(handle).build(theme),
        )
        .into_any_element(),
        None => input.build(theme).into_any_element(),
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .child(div().flex_1().min_w(px(0.0)).child(input))
        .child(
            div()
                .flex()
                .flex_row()
                .ml(spacing.sp_1_5)
                .items_center()
                // The old `size-5` (20px) add icon, green.
                .child(reorder_icon_button(
                    format!("alcom-settings-launch-arg-add-{index}"),
                    Icon::CirclePlus,
                    green,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(Some(SettingsDialog::LaunchArguments(dialog))) =
                            this.settings.as_mut().map(|screen| &mut screen.dialog)
                        {
                            dialog.add_after(index);
                        }
                        cx.notify();
                    }),
                ))
                // The old `size-5` (20px) remove icon, red.
                .child(reorder_icon_button(
                    format!("alcom-settings-launch-arg-remove-{index}"),
                    Icon::CircleMinus,
                    red,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(Some(SettingsDialog::LaunchArguments(dialog))) =
                            this.settings.as_mut().map(|screen| &mut screen.dialog)
                        {
                            dialog.remove(index);
                        }
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            // The old `size-2.5` (10px) arrows in `h-5`
                            // buttons: the kit's closest square size is
                            // `icon-xs`; up disables on the first row.
                            reorder_icon_button(
                                format!("alcom-settings-launch-arg-up-{index}"),
                                Icon::ArrowUp,
                                theme.colors.foreground,
                                px(10.0),
                                index == 0,
                                theme,
                                cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                    if let Some(Some(SettingsDialog::LaunchArguments(dialog))) =
                                        this.settings.as_mut().map(|screen| &mut screen.dialog)
                                    {
                                        dialog.move_up(index);
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(reorder_icon_button(
                            format!("alcom-settings-launch-arg-down-{index}"),
                            Icon::ArrowDown,
                            theme.colors.foreground,
                            px(10.0),
                            index + 1 >= len,
                            theme,
                            cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                if let Some(Some(SettingsDialog::LaunchArguments(dialog))) =
                                    this.settings.as_mut().map(|screen| &mut screen.dialog)
                                {
                                    dialog.move_down(index);
                                }
                                cx.notify();
                            }),
                        )),
                ),
        )
}

/// One default-view launch-argument row: the disabled input plus the
/// disabled button column (the old `ReorderableList disabled` renders
/// the buttons inert — `unity-arguments-settings.tsx`'s default view).
fn launch_arg_default_row(theme: &Theme, index: usize, value: &str) -> Div {
    let spacing = &theme.spacing;
    let name = SharedString::from(format!("alcom-settings-launch-arg-default-{index}"));
    let input = Input::new(name, value.to_string())
        .disabled(true)
        .build(theme);
    let green = rgb(0x008000);
    let red = rgb(0xff0000);
    // The shared builder keeps both row states on the kit's one square
    // size — the old `ReorderableList disabled` renders the same buttons
    // inert, and a disabled button never fires its handler.
    let disabled_button = |id: String, icon: Icon, color: Rgba, icon_size: Pixels| {
        reorder_icon_button(
            id,
            icon,
            color,
            icon_size,
            true,
            theme,
            |_: &ClickEvent, _: &mut Window, _: &mut App| {},
        )
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .child(div().flex_1().min_w(px(0.0)).child(input))
        .child(
            div()
                .flex()
                .flex_row()
                .ml(spacing.sp_1_5)
                .items_center()
                .child(disabled_button(
                    format!("alcom-settings-launch-arg-default-add-{index}"),
                    Icon::CirclePlus,
                    green,
                    px(20.0),
                ))
                .child(disabled_button(
                    format!("alcom-settings-launch-arg-default-remove-{index}"),
                    Icon::CircleMinus,
                    red,
                    px(20.0),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(disabled_button(
                            format!("alcom-settings-launch-arg-default-up-{index}"),
                            Icon::ArrowUp,
                            theme.colors.foreground,
                            px(10.0),
                        ))
                        .child(disabled_button(
                            format!("alcom-settings-launch-arg-default-down-{index}"),
                            Icon::ArrowDown,
                            theme.colors.foreground,
                            px(10.0),
                        )),
                ),
        )
}

/// One environment-variable row: the name (1/3) and value (flex-1)
/// inputs plus the old `ReorderableList` buttons — the settings dialog's
/// row (`app/_main/settings/index.tsx`'s `renderItem` + the shared
/// `ReorderableList.tsx` affordances).
#[allow(clippy::too_many_arguments)]
fn env_var_row(
    theme: &Theme,
    index: usize,
    name: &str,
    value: &str,
    name_placeholder: SharedString,
    value_placeholder: SharedString,
    name_field: Option<&FocusHandle>,
    value_field: Option<&FocusHandle>,
    len: usize,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let green = rgb(0x008000);
    let red = rgb(0xff0000);

    let name_key: SharedString = format!("alcom-settings-env-name-{index}").into();
    let name_input = Input::new(name_key, name.to_string()).placeholder(name_placeholder);
    let name_input = match name_field {
        Some(handle) => FocusedFieldElement::new(
            handle.clone(),
            cx.entity().clone(),
            name_input.focus_handle(handle).build(theme),
        )
        .into_any_element(),
        None => name_input.build(theme).into_any_element(),
    };
    let value_key: SharedString = format!("alcom-settings-env-value-{index}").into();
    let value_input = Input::new(value_key, value.to_string()).placeholder(value_placeholder);
    let value_input = match value_field {
        Some(handle) => FocusedFieldElement::new(
            handle.clone(),
            cx.entity().clone(),
            value_input.focus_handle(handle).build(theme),
        )
        .into_any_element(),
        None => value_input.build(theme).into_any_element(),
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .w(gpui::relative(1.0 / 3.0))
                .min_w(px(0.0))
                .child(name_input),
        )
        .child(
            div()
                .ml(spacing.sp_1)
                .flex_1()
                .min_w(px(0.0))
                .child(value_input),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .ml(spacing.sp_1_5)
                .items_center()
                // The old `size-5` (20px) add icon, green.
                .child(reorder_icon_button(
                    format!("alcom-settings-env-add-{index}"),
                    Icon::CirclePlus,
                    green,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(Some(SettingsDialog::EnvironmentVariables(dialog))) =
                            this.settings.as_mut().map(|screen| &mut screen.dialog)
                        {
                            dialog.add_after(index);
                        }
                        cx.notify();
                    }),
                ))
                // The old `size-5` (20px) remove icon, red.
                .child(reorder_icon_button(
                    format!("alcom-settings-env-remove-{index}"),
                    Icon::CircleMinus,
                    red,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(Some(SettingsDialog::EnvironmentVariables(dialog))) =
                            this.settings.as_mut().map(|screen| &mut screen.dialog)
                        {
                            dialog.remove(index);
                        }
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            // The old `size-2.5` (10px) arrows in `h-5`
                            // buttons: the kit's closest square size is
                            // `icon-xs`; up disables on the first row.
                            reorder_icon_button(
                                format!("alcom-settings-env-up-{index}"),
                                Icon::ArrowUp,
                                theme.colors.foreground,
                                px(10.0),
                                index == 0,
                                theme,
                                cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                    if let Some(Some(SettingsDialog::EnvironmentVariables(
                                        dialog,
                                    ))) = this.settings.as_mut().map(|screen| &mut screen.dialog)
                                    {
                                        dialog.move_up(index);
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(reorder_icon_button(
                            format!("alcom-settings-env-down-{index}"),
                            Icon::ArrowDown,
                            theme.colors.foreground,
                            px(10.0),
                            index + 1 >= len,
                            theme,
                            cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                if let Some(Some(SettingsDialog::EnvironmentVariables(dialog))) =
                                    this.settings.as_mut().map(|screen| &mut screen.dialog)
                                {
                                    dialog.move_down(index);
                                }
                                cx.notify();
                            }),
                        )),
                ),
        )
}

/// The launch-arguments editor's body: the customize toggle, the editable
/// (or disabled default) list, and the reset/error row.
fn launch_arguments_content(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let (customize, displayed, error_key) = match &screen.dialog {
        Some(SettingsDialog::LaunchArguments(dialog)) => (
            dialog.customize,
            dialog.displayed().to_vec(),
            dialog.error_key(),
        ),
        _ => return div(),
    };
    screen
        .dialog_field_fhs
        .resize_with(displayed.len(), || cx.focus_handle());
    let fhs = screen.dialog_field_fhs.clone();
    let weak = cx.entity().downgrade();

    let toggle = Button::new(
        "alcom-settings-toggle-launch-args",
        t(if customize {
            "projects:dialog:use default command line arguments"
        } else {
            "projects:dialog:customize command line arguments"
        }),
    )
    .on_click(on_settings_click(&weak, |screen, cx| {
        if let Some(SettingsDialog::LaunchArguments(dialog)) = screen.dialog.as_mut() {
            dialog.customize = !dialog.customize;
        }
        cx.notify();
    }))
    .build(theme);

    let mut body = div().child(toggle);
    if customize {
        let list: AnyElement = if displayed.is_empty() {
            div()
                .flex()
                .items_center()
                .child(t("projects:empty command line arguments"))
                .child(
                    div().m(spacing.sp_2).child(
                        Button::new("alcom-settings-add-launch-arg", t("general:button:add"))
                            .on_click(on_settings_click(&weak, |screen, cx| {
                                if let Some(SettingsDialog::LaunchArguments(dialog)) =
                                    screen.dialog.as_mut()
                                {
                                    dialog.args.push(String::new());
                                }
                                cx.notify();
                            }))
                            .build(theme),
                    ),
                )
                .into_any_element()
        } else {
            // The old `table w-full my-2` of argument rows, each with the
            // `ReorderableList` buttons.
            let mut column = div().flex().flex_col();
            let len = displayed.len();
            for (index, arg) in displayed.iter().enumerate() {
                column = column.child(launch_arg_row(theme, index, arg, fhs.get(index), len, cx));
            }
            column.into_any_element()
        };
        body = body.child(div().my(spacing.sp_2).child(list));
        let reset = Button::new(
            "alcom-settings-reset-launch-args",
            t("general:button:reset"),
        )
        .on_click(on_settings_click(&weak, |screen, cx| {
            if let Some(SettingsDialog::LaunchArguments(dialog)) = screen.dialog.as_mut() {
                dialog.args = dialog.default_args.clone();
            }
            cx.notify();
        }))
        .build(theme);
        body = body.child(
            div()
                .flex()
                .gap(spacing.sp_1)
                .m(spacing.sp_1)
                .items_center()
                .child(reset)
                .child(
                    div()
                        .text_color(theme.colors.destructive)
                        .whitespace_normal()
                        .child(error_key.map(t).unwrap_or_default()),
                ),
        );
    } else {
        // The old default view: `ReorderableList disabled` — the inputs
        // and the row buttons both render inert.
        let mut column = div().my(spacing.sp_2).flex().flex_col();
        for (index, arg) in displayed.iter().enumerate() {
            column = column.child(launch_arg_default_row(theme, index, arg));
        }
        body = body.child(column);
    }
    body
}

/// The environment-variables editor's body: the reorderable name/value
/// rows and the always-rendered error line.
fn environment_variables_content(
    screen: &mut SettingsScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let name_placeholder: SharedString = t("settings:environment variable name").into();
    let value_placeholder: SharedString = t("settings:environment variable value").into();
    let (entries, error_key) = match &screen.dialog {
        Some(SettingsDialog::EnvironmentVariables(dialog)) => {
            (dialog.entries.clone(), dialog.error_key())
        }
        _ => return div(),
    };
    screen
        .dialog_field_fhs
        .resize_with(entries.len() * 2, || cx.focus_handle());
    let fhs = screen.dialog_field_fhs.clone();
    let weak = cx.entity().downgrade();

    let mut body = div();
    if entries.is_empty() {
        body = body.child(
            div()
                .flex()
                .items_center()
                .child(t("settings:no environment variables"))
                .child(
                    div().m(spacing.sp_2).child(
                        Button::new("alcom-settings-add-env", t("general:button:add"))
                            .on_click(on_settings_click(&weak, |screen, cx| {
                                if let Some(SettingsDialog::EnvironmentVariables(dialog)) =
                                    screen.dialog.as_mut()
                                {
                                    dialog.entries.push((String::new(), String::new()));
                                }
                                cx.notify();
                            }))
                            .build(theme),
                    ),
                ),
        );
    } else {
        // The old `table w-full my-2` of name/value rows, each with the
        // `ReorderableList` buttons.
        let mut column = div().flex().flex_col();
        let len = entries.len();
        for (index, (name, value)) in entries.iter().enumerate() {
            column = column.child(env_var_row(
                theme,
                index,
                name,
                value,
                name_placeholder.clone(),
                value_placeholder.clone(),
                fhs.get(index * 2),
                fhs.get(index * 2 + 1),
                len,
                cx,
            ));
        }
        body = body.child(div().my(spacing.sp_2).child(column));
    }
    body = body.child(
        div()
            .text_color(theme.colors.destructive)
            .whitespace_normal()
            .child(error_key.map(t).unwrap_or_default()),
    );
    body
}

/// The ALCOM card's licenses paragraph: the old `<p>` around
/// `tc("settings:licenses description")` with its `<l>` in-app link. The
/// kit's rich runs carry no click, so the link renders as its own
/// clickable, underlined element.
fn licenses_paragraph(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    weak: &gpui::WeakEntity<ProjectsView>,
) -> Div {
    let rich = locales.translate_rich(language, "settings:licenses description", &Values::new());
    let mut row = div()
        .flex()
        .items_center()
        .text_size(theme.typography.base)
        .whitespace_normal();
    let mut pending = String::new();
    for node in rich.nodes() {
        match node {
            crate::i18n::RichNode::Text(text) => pending.push_str(text),
            crate::i18n::RichNode::Element {
                tag: crate::i18n::InlineTag::InternalLink,
                children,
            } => {
                if !pending.is_empty() {
                    row = row.child(div().child(std::mem::take(&mut pending)));
                }
                let text = rich_plain_text(children);
                row = row.child({
                    let mut link = div()
                        .cursor_pointer()
                        .underline()
                        .child(gpui::StyledText::new(text));
                    link.interactivity()
                        .on_click(on_settings_click(weak, |screen, cx| {
                            screen.licenses_open = true;
                            cx.notify();
                        }));
                    link
                });
            }
            _ => pending.push_str(&rich_plain_text(std::slice::from_ref(node))),
        }
    }
    if !pending.is_empty() {
        row = row.child(div().child(pending));
    }
    row
}

/// The plain text of a rich node tree.
fn rich_plain_text(nodes: &[crate::i18n::RichNode]) -> String {
    let mut text = String::new();
    for node in nodes {
        match node {
            crate::i18n::RichNode::Text(value) => text.push_str(value),
            crate::i18n::RichNode::Element { children, .. } => {
                text.push_str(&rich_plain_text(children))
            }
        }
    }
    text
}
