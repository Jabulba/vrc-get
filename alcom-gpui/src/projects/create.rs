/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The create-project dialog — ticket #031.
//!
//! Port of the old UI's `vrc-get-gui/app/_main/projects/-create-project.tsx`
//! (`createProject` :40, `MissingUnityPackagesDialog` :90, `DialogBase`
//! :126, `EnteringInformation` :156, `UnityVersion` :356, `CreatingProject`
//! :375) and its `components/TemplateSelect.tsx` select.
//!
//! The dialog phases map the old `dialog` stack: `EnteringInformation` →
//! `CreatingProject` (the old `dialog.replace`) → either the
//! `MissingUnityPackagesDialog` (the old `dialog.askClosing` — its Close
//! returns without toast, navigation, or list invalidation) or the success
//! path (close + success toast + list refresh + navigate to the new
//! project's manage screen). A creation failure toasts the thrown error and
//! closes the dialog (the old `using dialog` disposes the spinner when
//! `createProject`'s scope exits).
//!
//! The old UI's three selects (template / Unity version / location) are
//! radix `Select`s whose shadcn surfaces
//! (`components/ui/select.tsx`) ride the kit's grouped
//! [`crate::widgets::form::Select`] constructor — group labels, value
//! parts, placeholder mode, and the chevron — so this module only builds
//! the item/group data and the host wiring. The chevron menu's "Add
//! Existing Project" flow lives in [`crate::projects_view`].

use std::path::PathBuf;
use std::sync::Arc;

use alcom_core::operations::projects::{TauriProjectCreationInformation, TauriProjectTemplateInfo};
use alcom_core::project_name::TauriProjectDirCheckResult;
use alcom_core::state::TemplatesState;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FocusHandle, Rgba, SharedString, Window, div};

use crate::i18n::{Language, LocaleSet, Values};
use crate::packages::templates::{TemplateCategory, template_category, template_name_key};
use crate::projects::dialogs::{
    CopyHintColor, CopyNameCheck, content_shell, copy_name_hint, focused_name_field, footer_row,
    paragraph, rich, spinner,
};
use crate::projects::icons::Icon;
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::on_view_open_change;
use crate::widgets::button::Button;
use crate::widgets::form::{Select, SelectGroup, SelectItem};
use crate::widgets::input::Input;

/// The create dialog's phase — the old `createProject`'s dialog states.
pub(crate) enum CreatePhase {
    /// `EnteringInformation`: the template / Unity-version / name /
    /// location form (the old `DialogBase`'s Cancel and Create buttons).
    Entering,
    /// `CreatingProject`: the spinner; DialogBase renders both buttons
    /// disabled (the old flow passes no handlers while creating).
    Creating,
    /// `MissingUnityPackagesDialog` (the old `askClosing` sub-dialog):
    /// the creation stopped for missing Unity packages; its Close returns
    /// to the caller without toast, navigation, or list invalidation.
    MissingUnityPackages {
        /// The missing package paths the core reported.
        paths: Vec<String>,
    },
}

/// The create dialog's state.
pub(crate) struct CreateProjectDialogState {
    /// The current phase.
    pub(crate) phase: CreatePhase,
    /// The creation information the fetch returned: the template list,
    /// the favorites, the last-used template, the recent locations, the
    /// default path, and the template-store version.
    pub(crate) info: TauriProjectCreationInformation,
    /// The template store the information was fetched with:
    /// `create_project` re-reads it through `templates_version`, so the
    /// fetch and the creation must share one store (the old GUI's managed
    /// `TemplatesState` role — the flow holds its own).
    pub(crate) templates_state: Arc<TemplatesState>,
    /// The selected template id.
    pub(crate) template_id: String,
    /// The selected Unity version.
    pub(crate) unity_version: String,
    /// The raw name input; trimmed on create. The old UI initializes it
    /// to the literal `"New Project"` (unlocalized).
    pub(crate) name_raw: String,
    /// The project's parent directory.
    pub(crate) location: PathBuf,
    /// The location the last picker selection landed on — the location
    /// menu lists it first when the recent list does not contain it.
    pub(crate) last_picked_location: PathBuf,
    /// The debounced directory-name check (the old `useProjectNameCheck`).
    pub(crate) check: CopyNameCheck,
    /// The template select's menu open state.
    pub(crate) template_menu_open: bool,
    /// The Unity-version select's menu open state.
    pub(crate) unity_menu_open: bool,
    /// The location select's menu open state.
    pub(crate) location_menu_open: bool,
    /// One focus handle per template menu item (resized on render).
    pub(crate) template_handles: Vec<FocusHandle>,
    /// One focus handle per Unity-version menu item (resized on render).
    pub(crate) unity_handles: Vec<FocusHandle>,
    /// One focus handle per location menu item (resized on render).
    pub(crate) location_handles: Vec<FocusHandle>,
    /// The template select's trigger handle (the menu returns focus to it
    /// — radix's `onCloseAutoFocus`).
    pub(crate) template_trigger_fh: FocusHandle,
    /// The Unity-version select's trigger handle.
    pub(crate) unity_trigger_fh: FocusHandle,
    /// The location select's trigger handle.
    pub(crate) location_trigger_fh: FocusHandle,
}

/// The create dialog's three select menus — the single-open coordinator's
/// participants ([`set_dialog_menu_open`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogMenu {
    Template,
    Unity,
    Location,
}

/// The dialog's three selects keep one menu open at a time (the old
/// radix selects dismiss each other on outside interaction): opening one
/// closes the other two; closing leaves the siblings alone.
pub(crate) fn set_dialog_menu_open(
    template_menu_open: &mut bool,
    unity_menu_open: &mut bool,
    location_menu_open: &mut bool,
    menu: DialogMenu,
    open: bool,
) {
    if open {
        if menu != DialogMenu::Template {
            *template_menu_open = false;
        }
        if menu != DialogMenu::Unity {
            *unity_menu_open = false;
        }
        if menu != DialogMenu::Location {
            *location_menu_open = false;
        }
    }
    match menu {
        DialogMenu::Template => *template_menu_open = open,
        DialogMenu::Unity => *unity_menu_open = open,
        DialogMenu::Location => *location_menu_open = open,
    }
}

/// The initial template selection — the old `useState` initializer: the
/// last-used template when it exists, is available, and has Unity
/// versions, otherwise the first template.
pub(crate) fn initial_template_id(
    templates: &[TauriProjectTemplateInfo],
    last_used: Option<&str>,
) -> String {
    if let Some(last) = last_used
        && let Some(template) = templates.iter().find(|t| t.id == last)
        && template.available
        && !template.unity_versions.is_empty()
    {
        return template.id.clone();
    }
    templates.first().map(|t| t.id.clone()).unwrap_or_default()
}

/// The Unity versions of the template `template_id` — the old
/// `templateById.get(templateId)?.unity_versions ?? []`.
pub(crate) fn unity_versions_of<'a>(
    templates: &'a [TauriProjectTemplateInfo],
    template_id: &str,
) -> &'a [String] {
    templates
        .iter()
        .find(|t| t.id == template_id)
        .map(|t| t.unity_versions.as_slice())
        .unwrap_or_default()
}

/// The initial Unity version — the old `useState` initializer: the
/// selected template's first version, falling back to the first
/// template's first version.
pub(crate) fn initial_unity_version(
    templates: &[TauriProjectTemplateInfo],
    template_id: &str,
) -> String {
    unity_versions_of(templates, template_id)
        .first()
        .or_else(|| templates.first().and_then(|t| t.unity_versions.first()))
        .cloned()
        .unwrap_or_default()
}

/// The Unity version after the template changes — the old `useEffect`
/// reset: the new template's first version (a template with no versions
/// is unreachable through the menu, so this is the degenerate case).
pub(crate) fn unity_version_on_template_change(
    templates: &[TauriProjectTemplateInfo],
    template_id: &str,
) -> String {
    unity_versions_of(templates, template_id)
        .first()
        .cloned()
        .unwrap_or_default()
}

/// Whether the Create button is enabled — the old `canCreateProject`:
/// not checking, and not `AlreadyExists`/`InvalidNameForFolderName`.
/// (Warnings — compatibility symbols, wide characters — still allow
/// creating, like the copy dialog's rule.)
pub(crate) fn create_enabled(check: &CopyNameCheck) -> bool {
    match check {
        CopyNameCheck::Checking => false,
        CopyNameCheck::Done(
            TauriProjectDirCheckResult::AlreadyExists
            | TauriProjectDirCheckResult::InvalidNameForFolderName,
        ) => false,
        CopyNameCheck::Done(_) => true,
    }
}

/// One template menu group — the old `templatesByCategory` entry.
pub(crate) struct TemplateGroup {
    /// The localized group label's key
    /// (`projects:template-category:<category>`).
    pub(crate) label_key: &'static str,
    /// The group's template indices, in the template list's order.
    pub(crate) templates: Vec<usize>,
}

/// The template menu's groups — the old `templatesByCategory`: favorites
/// first, then builtin/alcom/vcc; empty groups drop. A favorited template
/// appears in both favorites and its own category (the old loop pushes to
/// both).
pub(crate) fn template_groups(
    templates: &[TauriProjectTemplateInfo],
    favorites: &[String],
) -> Vec<TemplateGroup> {
    let mut builtin = Vec::new();
    let mut alcom = Vec::new();
    let mut vcc = Vec::new();
    let mut favorite_indices = Vec::new();
    for (index, template) in templates.iter().enumerate() {
        if favorites.iter().any(|favorite| favorite == &template.id) {
            favorite_indices.push(index);
        }
        match template_category(&template.id) {
            TemplateCategory::Builtin => builtin.push(index),
            TemplateCategory::Alcom => alcom.push(index),
            TemplateCategory::Vcc => vcc.push(index),
        }
    }
    let mut groups = vec![
        TemplateGroup {
            label_key: "projects:template-category:favorites",
            templates: favorite_indices,
        },
        TemplateGroup {
            label_key: "projects:template-category:builtin",
            templates: builtin,
        },
        TemplateGroup {
            label_key: "projects:template-category:alcom",
            templates: alcom,
        },
        TemplateGroup {
            label_key: "projects:template-category:vcc",
            templates: vcc,
        },
    ];
    groups.retain(|group| !group.templates.is_empty());
    groups
}

/// Whether the template menu item is disabled — the old
/// `!template.available || template.unity_versions.length === 0`.
pub(crate) fn template_item_disabled(template: &TauriProjectTemplateInfo) -> bool {
    !template.available || template.unity_versions.is_empty()
}

/// The template item's label — the old `projectTemplateName`: the
/// localized name for the three known templates, the display name
/// otherwise.
pub(crate) fn template_item_label(
    template: &TauriProjectTemplateInfo,
    locales: &LocaleSet,
    language: Language,
) -> SharedString {
    match template_name_key(&template.id) {
        Some(key) => locales.t(language, key, &Values::new()).into_owned().into(),
        None => template.display_name.clone().into(),
    }
}

/// One Unity-version menu item.
pub(crate) struct UnityVersionOption {
    /// The version string.
    pub(crate) version: String,
    /// Whether the old "Latest" badge applies: the first version when
    /// there is more than one (`unityVersions.length === 1 ? "" :
    /// versions[0]` — a single version never equals the empty marker).
    pub(crate) latest: bool,
}

/// The Unity-version menu items — the old `unityVersions.map(...)`.
pub(crate) fn unity_version_options(versions: &[String]) -> Vec<UnityVersionOption> {
    versions
        .iter()
        .enumerate()
        .map(|(index, version)| UnityVersionOption {
            version: version.clone(),
            latest: index == 0 && versions.len() > 1,
        })
        .collect()
}

/// The label parts of a Unity-version item — the old `UnityVersion`
/// fragment (`-create-project.tsx:356`): the version string, then the
/// green `text-success` "Latest" badge when the badge applies. The old
/// radix `Select` portals the selected item's label into the trigger's
/// value node, so the trigger and the menu item render the same parts.
fn unity_version_parts(
    option: &UnityVersionOption,
    latest_label: &str,
    success: Rgba,
) -> Vec<(SharedString, Option<Rgba>)> {
    let mut parts = vec![(SharedString::from(option.version.clone()), None)];
    if option.latest {
        parts.push((SharedString::from(latest_label), Some(success)));
    }
    parts
}

/// The location menu's items — the old markup: `lastPickedLocation` first
/// when the recent list does not already contain it, then the recent
/// locations. The old component receives the config's order (most recent
/// last) reversed, so the menu shows the most recent first.
pub(crate) fn location_items(last_picked: &str, recent: &[String]) -> Vec<String> {
    let mut items: Vec<String> = recent.iter().rev().cloned().collect();
    if !items.iter().any(|recent| recent == last_picked) {
        items.insert(0, last_picked.to_string());
    }
    items
}

/// Builds the dialog's initial state — the old `useState` initializers:
/// the template/Unity-version selection above, the raw name `"New
/// Project"`, the default location as both the location and the
/// last-picked marker, and the initial (checking) name check.
pub(crate) fn initial_state(
    info: TauriProjectCreationInformation,
    templates_state: Arc<TemplatesState>,
    cx: &mut Context<ProjectsView>,
) -> CreateProjectDialogState {
    let template_id = initial_template_id(info.templates(), info.last_used_template());
    let unity_version = initial_unity_version(info.templates(), &template_id);
    let location = PathBuf::from(info.default_path());
    CreateProjectDialogState {
        phase: CreatePhase::Entering,
        info,
        templates_state,
        template_id,
        unity_version,
        name_raw: "New Project".to_string(),
        location: location.clone(),
        last_picked_location: location,
        check: CopyNameCheck::Checking,
        template_menu_open: false,
        unity_menu_open: false,
        location_menu_open: false,
        template_handles: Vec::new(),
        unity_handles: Vec::new(),
        location_handles: Vec::new(),
        template_trigger_fh: cx.focus_handle(),
        unity_trigger_fh: cx.focus_handle(),
        location_trigger_fh: cx.focus_handle(),
    }
}

/// Builds the create dialog's content — the phase switch: `Entering` (the
/// form), `Creating` (the spinner), `MissingUnityPackages` (the description
/// the path list, and the Close footer). The title comes from
/// [`crate::projects::dialogs::build`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &mut CreateProjectDialogState,
    dialog_field: Option<&FocusHandle>,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    match &state.phase {
        CreatePhase::Creating => {
            // `CreatingProject`: the `w-5 h-5 animate-spin` RefreshCw +
            // the message; DialogBase renders both buttons disabled.
            let body = div()
                .flex()
                .items_center()
                .gap(spacing.sp_2)
                .child(spinner(
                    Icon::RefreshCw,
                    colors.foreground,
                    spacing.sp_5,
                    "alcom-projects-create-busy",
                ))
                .child(
                    div()
                        .text_size(theme.typography.base)
                        .child(t("projects:creating project...")),
                );
            let footer = footer_row(
                theme,
                vec![
                    Button::new("alcom-projects-create-cancel", t("general:button:cancel"))
                        .disabled(true)
                        .build(theme),
                    Button::new("alcom-projects-create-create", t("projects:button:create"))
                        .disabled(true)
                        .build(theme),
                ],
            );
            return content_shell(theme, body, footer);
        }
        CreatePhase::MissingUnityPackages { paths } => {
            // `MissingUnityPackagesDialog`: the description paragraph +
            // the `ul.list-disc.ml-4.mt-2` path list (gpui has no list
            // rendering — the bullet character stands in, the documented
            // approximation the package dialogs use). The footer is the
            // Close button only.
            let mut list = div().flex().flex_col().ml(spacing.sp_4).mt(spacing.sp_2);
            for path in paths {
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(spacing.sp_1)
                        .child(div().text_size(theme.typography.base).child("•"))
                        .child(
                            div()
                                .text_size(theme.typography.base)
                                // The old `<li className="break-all">`
                                // (`-create-project.tsx:109`); gpui has no
                                // break-all — word wrapping instead
                                // (documented deviation).
                                .whitespace_normal()
                                .child(path.clone()),
                        ),
                );
            }
            let body = div()
                .child(paragraph(
                    theme,
                    rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:missing unitypackages description",
                        &Values::new(),
                    ),
                ))
                .child(list);
            let footer = footer_row(
                theme,
                vec![
                    Button::new(
                        "alcom-projects-create-missing-close",
                        t("general:button:close"),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                        // The old `dialog.close()` — askClosing closes the
                        // whole dialog stack; `createProject` then returns
                        // without toast, navigation, or invalidation.
                        this.dialog = None;
                        cx.notify();
                    }))
                    .build(theme),
                ],
            );
            return content_shell(theme, body, footer);
        }
        CreatePhase::Entering => {}
    }

    // ── `EnteringInformation` ──
    let templates = state.info.templates();
    let group_data = template_groups(templates, state.info.favorite_templates());
    let unity_versions = unity_versions_of(templates, &state.template_id).to_vec();
    let unity_options = unity_version_options(&unity_versions);
    let last_picked = state.last_picked_location.to_string_lossy().into_owned();
    let location_paths = location_items(&last_picked, state.info.recent_project_locations());
    let selected_template = state.template_id.clone();
    let selected_unity = state.unity_version.clone();

    // Resize the menus' item handles to the displayed items.
    let template_item_count: usize = group_data.iter().map(|g| g.templates.len()).sum();
    state
        .template_handles
        .resize_with(template_item_count, || cx.focus_handle());
    state
        .unity_handles
        .resize_with(unity_options.len(), || cx.focus_handle());
    state
        .location_handles
        .resize_with(location_paths.len(), || cx.focus_handle());

    let weak = cx.entity().downgrade();

    // The template menu's groups: the localized labels + the items.
    let template_flat: Vec<usize> = group_data
        .iter()
        .flat_map(|group| group.templates.iter().copied())
        .collect();
    let template_groups_ui: Vec<SelectGroup> = group_data
        .iter()
        .map(|group| {
            SelectGroup::new(
                Some(t(group.label_key).into()),
                group
                    .templates
                    .iter()
                    .map(|&template_index| {
                        let template = &templates[template_index];
                        SelectItem::new(vec![(
                            template_item_label(template, locales, language),
                            None,
                        )])
                        .disabled(template_item_disabled(template))
                        .selected(template.id == selected_template)
                    })
                    .collect(),
            )
        })
        .collect();

    // The trigger's value: the selected template's label (the old
    // `SelectValue` renders the selected item's value).
    let template_value: SharedString = templates
        .iter()
        .find(|t| t.id == selected_template)
        .map(|t| template_item_label(t, locales, language))
        .unwrap_or_default();

    let template_select = Select::new_grouped(
        "alcom-projects-create-template",
        template_groups_ui,
        &state.template_handles,
    )
    .trigger_handle(&state.template_trigger_fh)
    .value_parts(vec![(template_value, None)])
    .open(state.template_menu_open)
    .on_open_change(on_view_open_change(&weak, |open, view, cx| {
        if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) = &mut view.dialog {
            set_dialog_menu_open(
                &mut state.template_menu_open,
                &mut state.unity_menu_open,
                &mut state.location_menu_open,
                DialogMenu::Template,
                open,
            );
        }
        cx.notify();
    }))
    .on_change({
        let weak_tmpl = weak.clone();
        move |index, _, app| {
            if let Some(view) = weak_tmpl.upgrade() {
                view.update(app, |view, cx| {
                    if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) =
                        &mut view.dialog
                    {
                        // The old `onValueChange`: select the template and
                        // reset the Unity version to its first version (the
                        // `useEffect` on `unityVersions`).
                        if let Some(&template_index) = template_flat.get(index)
                            && let Some(template) = state.info.templates().get(template_index)
                        {
                            state.template_id = template.id.clone();
                            state.unity_version = unity_version_on_template_change(
                                state.info.templates(),
                                &state.template_id,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        }
    });

    let latest_label = t("projects:latest");
    let unity_groups = vec![SelectGroup::new(
        None,
        unity_options
            .iter()
            .map(|option| {
                SelectItem::new(unity_version_parts(option, &latest_label, colors.success))
                    .selected(option.version == selected_unity)
            })
            .collect(),
    )];

    // The trigger's value: the selected item's parts — the old radix
    // Select portals the selected item's label into the trigger, so the
    // trigger shows the green "Latest" badge like the menu item.
    let unity_value_parts: Vec<(SharedString, Option<Rgba>)> = unity_options
        .iter()
        .find(|option| option.version == selected_unity)
        .map(|option| unity_version_parts(option, &latest_label, colors.success))
        .unwrap_or_else(|| vec![(SharedString::from(selected_unity.clone()), None)]);

    let unity_select = Select::new_grouped(
        "alcom-projects-create-unity",
        unity_groups,
        &state.unity_handles,
    )
    .trigger_handle(&state.unity_trigger_fh)
    .value_parts(unity_value_parts)
    .disabled(unity_versions.len() == 1)
    .open(state.unity_menu_open)
    .on_open_change(on_view_open_change(&weak, |open, view, cx| {
        if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) = &mut view.dialog {
            set_dialog_menu_open(
                &mut state.template_menu_open,
                &mut state.unity_menu_open,
                &mut state.location_menu_open,
                DialogMenu::Unity,
                open,
            );
        }
        cx.notify();
    }))
    .on_change({
        let weak_unity = weak.clone();
        move |index, _, app| {
            if let Some(view) = weak_unity.upgrade() {
                view.update(app, |view, cx| {
                    if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) =
                        &mut view.dialog
                        && let Some(option) = unity_options.get(index)
                    {
                        state.unity_version = option.version.clone();
                    }
                    cx.notify();
                });
            }
        }
    });

    // The old row: `flex items-center gap-1 whitespace-nowrap` — the label
    // plus the select; disabled while the template has a single version.
    let unity_row = div()
        .flex()
        .items_center()
        .gap(spacing.sp_1)
        .whitespace_nowrap()
        .child(
            div()
                .text_size(theme.typography.base)
                .whitespace_nowrap()
                .child(t("projects:template:unity version")),
        )
        .child(unity_select.build(theme));

    // The location menu: the old `Select value={""}` abuse — the trigger
    // always shows the placeholder (the current location, muted), and no
    // item is ever selected.
    let location_groups = vec![SelectGroup::new(
        None,
        location_paths
            .iter()
            .map(|path| SelectItem::new(vec![(SharedString::from(path.clone()), None)]))
            .collect(),
    )];
    let location_value = state.location.to_string_lossy().into_owned();

    let location_select = Select::new_grouped(
        "alcom-projects-create-location",
        location_groups,
        &state.location_handles,
    )
    .trigger_handle(&state.location_trigger_fh)
    .value_parts(vec![(SharedString::from(location_value), None)])
    .placeholder(true)
    .open(state.location_menu_open)
    .on_open_change(on_view_open_change(&weak, |open, view, cx| {
        if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) = &mut view.dialog {
            set_dialog_menu_open(
                &mut state.template_menu_open,
                &mut state.unity_menu_open,
                &mut state.location_menu_open,
                DialogMenu::Location,
                open,
            );
        }
        cx.notify();
    }))
    .on_change({
        let weak_loc = weak.clone();
        move |index, _, app| {
            if let Some(view) = weak_loc.upgrade() {
                view.update(app, |view, cx| {
                    if let Some(crate::projects::dialogs::ProjectDialog::Create(state)) =
                        &mut view.dialog
                    {
                        // The old `onValueChange`: the location only — the
                        // last-picked marker stays (the picker button moves it).
                        if let Some(path) = location_paths.get(index) {
                            state.location = PathBuf::from(path.clone());
                        }
                        // The location change re-runs the name check (the old
                        // query keys on the location).
                        view.schedule_create_check(cx);
                    }
                    cx.notify();
                });
            }
        }
    });

    // The old row: `flex gap-1 items-center` — the select plus the
    // `flex-none px-4` Select button (the directory picker).
    let location_row = div()
        .flex()
        .gap(spacing.sp_1)
        .items_center()
        .child(location_select.build(theme))
        .child(
            Button::new("alcom-projects-create-select", t("general:button:select"))
                .px(spacing.sp_4, spacing.sp_4)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.create_pick_location(cx);
                }))
                .build(theme)
                .flex_shrink_0(),
        );

    // The name input (the kit `Input`; the old `useId` htmlFor pairing has
    // no gpui equivalent).
    let name_input = Input::new("alcom-projects-create-name", state.name_raw.clone());

    // The hint: `projects:hint:path of creating project` with the
    // `<path>` chip — the same rich key the copy dialog renders.
    let hint_path = format!(
        "{}{}{}",
        state.location.display(),
        std::path::MAIN_SEPARATOR,
        state.name_raw.trim()
    );
    let hint = div()
        .text_size(theme.typography.sm)
        .whitespace_normal()
        .child(rich(
            theme,
            locales,
            language,
            "projects:hint:path of creating project",
            &Values::new().var("path", hint_path),
        ));

    // The old `ProjectNameCheckResult`: the spin while checking, the
    // semantic hint once the check lands (the copy dialog's component).
    let check = match copy_name_hint(&state.check) {
        None => div().flex().items_center().child(spinner(
            Icon::RefreshCw,
            colors.foreground,
            spacing.sp_5,
            "alcom-projects-create-checking",
        )),
        Some((color, key)) => div()
            .text_size(theme.typography.sm)
            .whitespace_normal()
            .text_color(match color {
                CopyHintColor::Success => colors.success,
                CopyHintColor::Destructive => colors.destructive,
                CopyHintColor::Warning => colors.warning,
            })
            .child(t(key)),
    };

    // The old `VStack`: `flex w-full flex-col gap-3`.
    let template_row = div()
        .flex()
        .gap(spacing.sp_1)
        .child(
            div()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(theme.typography.base)
                .child(t("projects:template")),
        )
        .child(template_select.build(theme));
    let body = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(spacing.sp_3)
        .child(template_row)
        .child(unity_row)
        .child(focused_name_field(name_input, theme, dialog_field, cx))
        .child(location_row)
        .child(hint)
        .child(check);

    let footer = footer_row(
        theme,
        vec![
            Button::new("alcom-projects-create-cancel", t("general:button:cancel"))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    // The old `dialog.close(null)` — `createProject`
                    // returns on the null result.
                    this.dialog = None;
                    cx.notify();
                }))
                .build(theme),
            Button::new("alcom-projects-create-create", t("projects:button:create"))
                .disabled(!create_enabled(&state.check))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.create_create(cx);
                }))
                .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(id: &str, versions: &[&str], available: bool) -> TauriProjectTemplateInfo {
        TauriProjectTemplateInfo {
            display_name: format!("display {id}"),
            id: id.to_string(),
            unity_versions: versions.iter().map(|v| v.to_string()).collect(),
            update_date: None,
            has_unitypackage: false,
            source_path: None,
            available,
        }
    }

    #[test]
    fn initial_template_prefers_an_eligible_last_used_template() {
        let templates = vec![
            template("com.anatawa12.vrc-get.a", &["1"], true),
            template("com.anatawa12.vrc-get.b", &["2"], true),
        ];
        assert_eq!(
            initial_template_id(&templates, Some("com.anatawa12.vrc-get.b")),
            "com.anatawa12.vrc-get.b"
        );
    }

    #[test]
    fn initial_template_falls_back_for_ineligible_last_used() {
        let templates = vec![
            template("com.anatawa12.vrc-get.a", &["1"], true),
            template("com.anatawa12.vrc-get.b", &["2"], false),
            template("com.anatawa12.vrc-get.c", &[], true),
        ];
        // Unavailable.
        assert_eq!(
            initial_template_id(&templates, Some("com.anatawa12.vrc-get.b")),
            "com.anatawa12.vrc-get.a"
        );
        // No Unity versions.
        assert_eq!(
            initial_template_id(&templates, Some("com.anatawa12.vrc-get.c")),
            "com.anatawa12.vrc-get.a"
        );
        // Unknown id.
        assert_eq!(
            initial_template_id(&templates, Some("nope")),
            "com.anatawa12.vrc-get.a"
        );
        // None.
        assert_eq!(
            initial_template_id(&templates, None),
            "com.anatawa12.vrc-get.a"
        );
    }

    #[test]
    fn initial_unity_version_is_the_templates_first_with_fallback() {
        let templates = vec![
            template("a", &["1.0", "2.0"], true),
            template("b", &["3.0"], true),
        ];
        assert_eq!(initial_unity_version(&templates, "b"), "3.0");
        // The selected template missing: the first template's first.
        assert_eq!(initial_unity_version(&templates, "nope"), "1.0");
    }

    #[test]
    fn template_change_resets_to_the_new_templates_first_version() {
        let templates = vec![
            template("a", &["1.0"], true),
            template("b", &["2.0", "3.0"], true),
        ];
        assert_eq!(unity_version_on_template_change(&templates, "b"), "2.0");
        // The degenerate no-version template: empty (the old useEffect sets
        // `undefined`, which renders as no value).
        let templates = vec![template("a", &[], true)];
        assert_eq!(unity_version_on_template_change(&templates, "a"), "");
    }

    #[test]
    fn create_enabled_mirrors_the_old_bad_name_list() {
        assert!(!create_enabled(&CopyNameCheck::Checking));
        for result in [
            TauriProjectDirCheckResult::Ok,
            TauriProjectDirCheckResult::MayCompatibilityProblem,
            TauriProjectDirCheckResult::WideChar,
        ] {
            assert!(create_enabled(&CopyNameCheck::Done(result)));
        }
        for result in [
            TauriProjectDirCheckResult::AlreadyExists,
            TauriProjectDirCheckResult::InvalidNameForFolderName,
        ] {
            assert!(!create_enabled(&CopyNameCheck::Done(result)));
        }
    }

    #[test]
    fn template_groups_are_favorites_then_categories_filtered_non_empty() {
        let templates = vec![
            template("com.anatawa12.vrc-get.builtin", &["1"], true),
            template("com.anatawa12.vrc-get.user.custom", &["1"], true),
            template("com.anatawa12.vrc-get.vcc.remote", &["1"], true),
        ];
        let favorites = vec!["com.anatawa12.vrc-get.vcc.remote".to_string()];
        let groups = template_groups(&templates, &favorites);
        let keys: Vec<_> = groups.iter().map(|g| g.label_key).collect();
        assert_eq!(
            keys,
            vec![
                "projects:template-category:favorites",
                "projects:template-category:builtin",
                "projects:template-category:alcom",
                "projects:template-category:vcc",
            ]
        );
        assert_eq!(groups[0].templates, vec![2]);
        assert_eq!(groups[1].templates, vec![0]);
        assert_eq!(groups[2].templates, vec![1]);
        assert_eq!(groups[3].templates, vec![2]);
    }

    #[test]
    fn template_groups_drop_empty_categories() {
        let templates = vec![template("com.anatawa12.vrc-get.builtin", &["1"], true)];
        let groups = template_groups(&templates, &[]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label_key, "projects:template-category:builtin");
    }

    #[test]
    fn template_item_disabled_rule() {
        assert!(template_item_disabled(&template("a", &["1"], false)));
        assert!(template_item_disabled(&template("a", &[], true)));
        assert!(!template_item_disabled(&template("a", &["1"], true)));
    }

    #[test]
    fn unity_version_options_mark_only_the_first_when_several() {
        let options = unity_version_options(&["1.0".to_string(), "2.0".to_string()]);
        assert!(options[0].latest);
        assert!(!options[1].latest);
        // A single version never shows the badge.
        let options = unity_version_options(&["1.0".to_string()]);
        assert!(!options[0].latest);
        assert!(unity_version_options(&[]).is_empty());
    }

    /// The trigger and the menu item render the same parts: the version,
    /// then the green badge part only when the badge applies (the old
    /// `UnityVersion` fragment, portaled into the trigger by radix).
    #[test]
    fn unity_version_parts_carry_the_badge_only_for_the_latest_option() {
        let success = Rgba {
            r: 0.3,
            g: 0.68,
            b: 0.31,
            a: 1.0,
        };
        let options = unity_version_options(&["1.0".to_string(), "2.0".to_string()]);
        // The latest (first of several): version + green badge.
        let parts = unity_version_parts(&options[0], "Latest", success);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0.as_str(), "1.0");
        assert_eq!(parts[0].1, None);
        assert_eq!(parts[1].0.as_str(), "Latest");
        assert_eq!(parts[1].1, Some(success));
        // A non-latest option: version only.
        let parts = unity_version_parts(&options[1], "Latest", success);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].1, None);
        // A single version never shows the badge.
        let single = unity_version_options(&["1.0".to_string()]);
        assert_eq!(unity_version_parts(&single[0], "Latest", success).len(), 1);
    }

    #[test]
    fn location_items_prepend_last_picked_and_reverse_the_config_order() {
        // The config's order is most-recent-last; the menu shows the most
        // recent first.
        let recent = vec!["/old".to_string(), "/new".to_string()];
        assert_eq!(
            location_items("/picked", &recent),
            vec!["/picked", "/new", "/old"]
        );
        // The last-picked marker already listed: no duplicate.
        assert_eq!(location_items("/new", &recent), vec!["/new", "/old"]);
    }

    /// The dialog's three selects keep one menu open at a time (the old
    /// radix selects dismiss each other): opening one closes the other
    /// two; closing leaves the siblings alone.
    #[test]
    fn dialog_selects_keep_one_menu_open() {
        let (mut template, mut unity, mut location) = (false, false, false);
        set_dialog_menu_open(
            &mut template,
            &mut unity,
            &mut location,
            DialogMenu::Template,
            true,
        );
        assert_eq!((template, unity, location), (true, false, false));
        set_dialog_menu_open(
            &mut template,
            &mut unity,
            &mut location,
            DialogMenu::Location,
            true,
        );
        assert_eq!((template, unity, location), (false, false, true));
        set_dialog_menu_open(
            &mut template,
            &mut unity,
            &mut location,
            DialogMenu::Location,
            false,
        );
        assert_eq!((template, unity, location), (false, false, false));
    }
}
