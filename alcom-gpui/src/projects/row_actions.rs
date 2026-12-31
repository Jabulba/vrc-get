/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Project actions shared by the library layouts and package manager.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::Icon;
use crate::projects_view::ProjectsView;
use crate::view_actions::on_view_action;
use crate::widgets::dropdown::MenuItem;
use alcom_core::operations::projects::TauriProject;
use gpui::{Context, WeakEntity};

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
        "projects:menuitem:open directory" => {
            (language.ui("library.open_directory"), Icon::FolderOpen)
        }
        "projects:menuitem:copy project" => (language.ui("common.copy_project"), Icon::Copy),
        "projects:set project display name" => {
            (language.ui("common.set_display_name"), Icon::Pencil)
        }
        "projects:remove project" => (language.ui("common.remove_project"), Icon::Trash2),
        "projects:menuitem:backup" => (language.ui("library.make_backup"), Icon::Archive),
        "projects:menuitem:change launch options" => (
            language.ui("common.launch_options"),
            Icon::SlidersHorizontal,
        ),
        "projects:menuitem:forget unity path" => {
            (language.ui("library.forget_unity_path"), Icon::RotateCcw)
        }
        _ => return MenuItem::new(locales.t(language, key, &Values::new()).into_owned()),
    };
    // Some shared labels contain explicit line breaks, notably the Japanese
    // editor action. Keep those breaks when the catalog supplies them.
    let item = if locales.t(language, key, &Values::new()).contains("<br") {
        MenuItem::new(
            locales
                .translate_rich(language, key, &Values::new())
                .to_plain_text(),
        )
    } else {
        MenuItem::new(label)
    }
    .icon(icon);
    match key {
        "projects:remove project" | "projects:menuitem:change launch options" => {
            item.separator_before()
        }
        _ => item,
    }
}

/// The project menu shared by every library layout.
pub fn menu_items(
    locales: &LocaleSet,
    language: Language,
    project: &TauriProject,
    loading: bool,
    weak: &WeakEntity<ProjectsView>,
) -> Vec<MenuItem> {
    let removed = !project.is_exists();
    let valid = project.is_valid();
    let t = |key| project_action(locales, language, key);
    let path = project.path().to_string();
    let open_disabled = removed || loading;
    let copy_disabled = removed || !valid;
    let display_disabled = removed || !valid;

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
