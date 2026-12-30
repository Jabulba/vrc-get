/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The project row/grid controls shared by both views — the old UI's
//! `FavoriteStarButton.tsx`, the ellipsis `DropdownMenu`s, and the
//! Open Unity / Manage / Migrate / Backup buttons of `-project-row.tsx` and
//! `-project-grid-item.tsx`.
//!
//! The menu items drive the view's interaction dialogs and the Open Unity
//! button drives the open-Unity flow (ticket #013); the manage/backup
//! pages and the migration/backup flows belong to later tickets.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes, svg_bytes_filled_with_width, svg_bytes_with_width};
use crate::projects::listing::PackageAction;
use crate::projects::unity::{OpenUnityButtonAction, UnityStatusInfo, open_unity_button_action};
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::on_view_action;
use crate::widgets::button::{Button, ButtonIcon, ButtonSize, ButtonVariant};
use crate::widgets::dropdown::MenuItem;
use alcom_core::operations::projects::TauriProject;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, SharedString, Stateful, Styled, WeakEntity, div, px, svg};

/// The hover group the row/grid item belongs to: a not-favorited or
/// disabled star is invisible until its row is hovered (the old `group`
/// + `group-hover:opacity-100` on the star).
pub(crate) const ROW_GROUP: &str = "alcom-projects-row";

/// The favorite star control — `FavoriteStarButton.tsx`: a 16px star whose
/// fill, stroke, color, and visibility encode the state.
///
/// * favorite, enabled: filled star, foreground color, stroke 1.5, visible;
/// * not favorite, enabled: outlined star, foreground at 30%, stroke 3,
///   invisible until hover (`opacity-0 group-hover:opacity-100` — the
///   resting capture shows it invisible);
/// * disabled: `StarOff`, foreground at 30%, stroke 1.5 when favorited
///   else 3, invisible.
pub fn favorite_star(
    theme: &Theme,
    project_path: &str,
    favorite: bool,
    disabled: bool,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let foreground = colors.foreground;
    let faded = foreground.opacity(0.3);

    let path = project_path.to_string();
    let mut control = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-projects-favorite-star-{path}"
        ))))
        .w(spacing.sp_4)
        .h(spacing.sp_4)
        .cursor_pointer();
    // The old `opacity-0 group-hover:opacity-100 hover:opacity-100`: the
    // disabled and not-favorited stars are invisible until their row (or
    // the star itself) is hovered.
    if disabled || !favorite {
        control = control
            .opacity(0.0)
            .group_hover(ROW_GROUP, |style| style.opacity(1.0))
            .hover(|style| style.opacity(1.0));
    }
    let (bytes, color) = if disabled {
        (
            svg_bytes_with_width(Icon::StarOff, faded, if favorite { 1.5 } else { 3.0 }),
            faded,
        )
    } else if favorite {
        (
            svg_bytes_filled_with_width(Icon::Star, foreground, 1.5),
            foreground,
        )
    } else {
        (svg_bytes_with_width(Icon::Star, faded, 3.0), faded)
    };

    let mut star = svg().data(&bytes).text_color(color).w_full().h_full();
    if !disabled && !favorite {
        // The old `hover:text-foreground` on the star itself.
        star = star.hover(|style| style.text_color(foreground));
    }
    control = control.child(div().w_full().h_full().child(star));
    if !disabled {
        control = control.on_click(cx.listener(move |this, _event, _window, cx| {
            this.toggle_favorite(&path, cx);
        }));
    }
    control
}

/// The row's ellipsis menu trigger — the old ghost icon button with
/// `hover:bg-primary/10 text-primary hover:text-primary`: 36px, primary
/// icon, opening the context menu at the pointer.
pub fn row_menu_ellipsis(
    theme: &Theme,
    project_path: &str,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let radii = &theme.radii;
    let path = project_path.to_string();

    div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-projects-row-menu-{path}"
        ))))
        .w(spacing.h_9)
        .h(spacing.h_9)
        .rounded(radii.md)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(colors.primary)
        .hover(|style| style.bg(colors.primary.opacity(0.1)))
        .on_click(cx.listener(move |this, event, _window, cx| {
            this.open_project_menu(
                path.clone(),
                crate::widgets::context_menu::ContextMenu::position_from_event(event),
                cx,
            );
        }))
        .child(
            div().w(spacing.sp_5).h(spacing.sp_5).child(
                svg()
                    .data(&svg_bytes(Icon::Ellipsis, colors.primary))
                    .text_color(colors.primary)
                    .w_full()
                    .h_full(),
            ),
        )
}

/// The grid item's ellipsis trigger — a plain ghost icon button (no primary
/// tint); `size-5` keeps the icon at 20px (the button's svg rule only
/// resizes icons without a `size-` class).
pub fn grid_menu_ellipsis(
    theme: &Theme,
    project_path: &str,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let path = project_path.to_string();
    Button::icon_only(ElementId::Name(SharedString::from(format!(
        "alcom-projects-grid-menu-{path}"
    ))))
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Icon)
    .icon(ButtonIcon::new(
        svg_bytes(Icon::Ellipsis, colors.accent_foreground),
        px(20.0),
        colors.accent_foreground,
    ))
    .on_click(cx.listener(move |this, event, _window, cx| {
        this.open_project_menu(
            path.clone(),
            crate::widgets::context_menu::ContextMenu::position_from_event(event),
            cx,
        );
    }))
    .build(theme)
}

/// The Open Unity button — the old `OpenUnityButton`: the label and click
/// action encode the project's Unity status (Opening spins and disables,
/// Open brings the window to front where supported, plain "Open Unity"
/// otherwise), the 1000ms double-click guard disables that row's states
/// for a second after a click, and the old `ButtonDisabledIfInvalid`
/// wrapper disables removed, invalid, or loading rows.
// The wide signature is the render contract: every parameter is an
// orthogonal input the button needs; bundling them would relocate the same
// references, not remove them.
#[allow(clippy::too_many_arguments)]
pub fn open_unity_button(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    project: &TauriProject,
    status: Option<&UnityStatusInfo>,
    guard: bool,
    loading: bool,
    table: bool,
    // The old navbar compensation: inside an `HNavBar` the button keeps
    // its 36px height instead of shrinking to `compact:h-8`
    // (components/layout.tsx:79-95).
    navbar: bool,
    // The old `divide-x` split (manage/index.tsx:847-864): squares the
    // right corners so the pair reads as one rounded box around the
    // 1px divider.
    split: bool,
    min_width: Option<gpui::Pixels>,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let invalid_button = !project.is_exists() || !project.is_valid();
    let (label_key, status_disabled, spinning, bring_to_front) =
        match open_unity_button_action(status) {
            OpenUnityButtonAction::Open => ("projects:button:open unity", false, false, false),
            OpenUnityButtonAction::Opening => ("projects:button:opening unity", true, true, false),
            OpenUnityButtonAction::BringToFront => {
                ("projects:button:bring unity to front", false, false, true)
            }
            OpenUnityButtonAction::AlreadyOpen => {
                ("projects:button:unity is open", true, false, false)
            }
        };
    let label: SharedString = locales
        .t(language, label_key, &Values::new())
        .into_owned()
        .into();
    let path = project.path().to_string();
    let unity_version = project.unity().to_string();
    let unity_revision = project.unity_revision().map(str::to_string);
    let mut button = Button::new(
        ElementId::Name(SharedString::from(format!(
            "alcom-projects-open-unity-{path}"
        ))),
        label,
    )
    .variant(ButtonVariant::Default)
    .size(ButtonSize::Default)
    .disabled(invalid_button || loading || guard);
    if spinning {
        // The old `LoaderCircle size-4 animate-spin`.
        button = button.icon(
            ButtonIcon::new(
                svg_bytes(Icon::LoaderCircle, theme.colors.foreground),
                px(16.0),
                theme.colors.foreground,
            )
            .spinning(true),
        );
    }
    if bring_to_front {
        button = button.on_click(cx.listener(move |_this, _event, _window, cx| {
            _this.bring_unity_to_front_clicked(path.clone(), cx);
        }));
    } else if !status_disabled {
        button = button.on_click(cx.listener(move |_this, _event, _window, cx| {
            _this.open_unity_clicked(
                path.clone(),
                Some(unity_version.clone()),
                unity_revision.clone(),
                cx,
            );
        }));
    }
    if navbar {
        button = button.navbar();
    }
    if split {
        button = button.rounded_right_none();
    }
    let button = button.build(theme);
    if table {
        let mut button = button.flex_1();
        if let Some(min_width) = min_width {
            button = button.min_w(min_width);
        }
        button
    } else {
        button
    }
}

/// Manage/Migrate for the original table and grid.
pub fn manage_or_migrate_button(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    project: &TauriProject,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let path = project.path().to_string();
    let invalid = !project.is_exists() || !project.is_valid();

    let action = PackageAction::for_project(project);
    let key = if action.migration() {
        "projects:button:migrate"
    } else {
        "projects:button:manage"
    };
    let variant = if action.migration() || action == PackageAction::UnityTooOld {
        ButtonVariant::Success
    } else {
        ButtonVariant::Info
    };
    let label: SharedString = locales.t(language, key, &Values::new()).into_owned().into();
    let disabled = !action.enabled() || invalid || loading;
    Button::new(
        ElementId::Name(SharedString::from(format!("alcom-projects-manage-{path}"))),
        label,
    )
    .variant(variant)
    .size(ButtonSize::Default)
    .disabled(disabled)
    .on_click(cx.listener(move |view, _, _, cx| view.open_project_packages(&path, cx)))
    .build(theme)
}

/// The Backup button: kit Success (uppercased "BACKUP"), disabled when the
/// project directory is removed or invalid.
pub fn backup_button(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    project_path: &str,
    disabled: bool,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let label: SharedString = locales
        .t(language, "projects:backup", &Values::new())
        .into_owned()
        .into();
    let path = project_path.to_string();
    Button::new(
        ElementId::Name(SharedString::from(format!("alcom-projects-backup-{path}"))),
        label,
    )
    .variant(ButtonVariant::Success)
    .size(ButtonSize::Default)
    .disabled(disabled)
    .on_click(cx.listener(move |_this, _event, _window, cx| {
        // The old row's BACKUP opens the standalone backup dialog
        // (`openSingleDialog(BackupProjectDialog, {projectPath})`).
        _this.open_backup_dialog(path.clone(), cx);
    }))
    .build(theme)
}

/// One row-menu item: the shape all four selections share — upgrade the
/// weak view handle and run `opener` with the project path.
fn menu_action_item(
    mut item: MenuItem,
    disabled: bool,
    destructive: bool,
    weak: &WeakEntity<ProjectsView>,
    path: String,
    opener: fn(&mut ProjectsView, String, &mut Context<ProjectsView>),
) -> MenuItem {
    if destructive {
        item = item.destructive();
    }
    item = item.on_select(on_view_action(weak, move |view, cx| {
        opener(view, path.clone(), cx)
    }));
    if disabled {
        item = item.disabled();
    }
    item
}

/// `menu_open_directory` needs no context; the uniform opener shape has
/// one, so it gets this adapter.
fn open_directory_action(view: &mut ProjectsView, path: String, _cx: &mut Context<ProjectsView>) {
    view.menu_open_directory(path);
}

/// `open_copy_dialog` takes the navigate-on-success flag; the list menu's
/// copy entry stays in place (the flag belongs to the manage entry), so
/// it gets this adapter.
fn open_list_copy_action(view: &mut ProjectsView, path: String, cx: &mut Context<ProjectsView>) {
    view.open_copy_dialog(path, false, cx);
}

/// `open_remove_dialog` takes the from-manage flag; the list menu's
/// remove entry derives `is_exists` from the loaded list (the flag
/// belongs to the manage entry), so it gets this adapter.
fn open_list_remove_action(view: &mut ProjectsView, path: String, cx: &mut Context<ProjectsView>) {
    view.open_remove_dialog(path, false, cx);
}

/// Native library and Manage menus use the same action names and icons.
pub(crate) fn project_action(
    locales: &LocaleSet,
    language: Language,
    key: &'static str,
) -> MenuItem {
    let (label, icon) = match key {
        "projects:menuitem:open directory" => ("Open directory", Icon::FolderOpen),
        "projects:menuitem:copy project" => ("Copy project", Icon::Copy),
        "projects:set project display name" => ("Set display name", Icon::Pencil),
        "projects:remove project" => ("Remove project", Icon::Trash2),
        "projects:menuitem:backup" => ("Make backup", Icon::Archive),
        "projects:menuitem:change launch options" => ("Launch options", Icon::SlidersHorizontal),
        "projects:menuitem:forget unity path" => ("Forget Unity path", Icon::RotateCcw),
        _ => return MenuItem::new(locales.t(language, key, &Values::new()).into_owned()),
    };
    let item = if language == Language::En {
        MenuItem::new(label)
    } else {
        MenuItem::new(
            locales
                .translate_rich(language, key, &Values::new())
                .to_plain_text(),
        )
    }
    .icon(icon);
    match key {
        "projects:remove project" | "projects:menuitem:change launch options" => {
            item.separator_before()
        }
        _ => item,
    }
}

/// The ellipsis menu's items. The table row (`-project-row.tsx`) and the
/// grid item (`-project-grid-item.tsx`) disable slightly differently;
/// `grid` selects the grid's rules. Selections drive the view's dialogs
/// (ticket #013); `loading` is the old `isFetching || inProgress`.
pub fn menu_items(
    locales: &LocaleSet,
    language: Language,
    project: &TauriProject,
    grid: bool,
    native: bool,
    loading: bool,
    weak: &WeakEntity<ProjectsView>,
) -> Vec<MenuItem> {
    let removed = !project.is_exists();
    let valid = project.is_valid();
    let t = |key| {
        if native {
            project_action(locales, language, key)
        } else {
            MenuItem::new(locales.t(language, key, &Values::new()).into_owned())
        }
    };
    let path = project.path().to_string();

    let (open_disabled, copy_disabled, display_disabled) = if grid {
        (removed || loading, !valid, removed || !valid)
    } else {
        (removed || loading, removed || !valid, removed || !valid)
    };

    vec![
        menu_action_item(
            t("projects:menuitem:open directory"),
            open_disabled,
            false,
            weak,
            path.clone(),
            open_directory_action,
        ),
        menu_action_item(
            t("projects:menuitem:copy project"),
            copy_disabled,
            false,
            weak,
            path.clone(),
            open_list_copy_action,
        ),
        menu_action_item(
            t("projects:set project display name"),
            display_disabled,
            false,
            weak,
            path.clone(),
            ProjectsView::open_rename_dialog,
        ),
        menu_action_item(
            t("projects:remove project"),
            loading,
            true,
            weak,
            path,
            open_list_remove_action,
        ),
    ]
}
