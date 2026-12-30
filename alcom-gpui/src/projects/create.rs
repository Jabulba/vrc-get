/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! State and validation for creating a project from a template.

use std::path::PathBuf;
use std::sync::Arc;

use alcom_core::operations::projects::{TauriProjectCreationInformation, TauriProjectTemplateInfo};
use alcom_core::project_name::TauriProjectDirCheckResult;
use alcom_core::state::TemplatesState;

use crate::projects::dialogs::CopyNameCheck;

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
    }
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
}
