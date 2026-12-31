/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects-list interaction dialogs (ticket #013): remove, rename
//! display name, copy project, and the two Unity-version dialogs
//! (`lib/open-unity.tsx`). State machines and button rules ported from
//! `components/RemoveProjectDialog.tsx`,
//! `components/SetProjectDisplayNameDialog.tsx`, and
//! `app/_main/projects/manage/-copy-project.tsx`.

use crate::{
    i18n::{Language, LocaleSet, RichStyle, Values},
    manage::standalone::BackupProgress,
    projects::create::CreateProjectDialogState,
    projects::unity::UnityInstallation,
    projects::unity_dependency::UnityDependencyDialogState,
    settings::LaunchArgumentsDialog,
    theme::Theme,
};
use alcom_core::project_name::TauriProjectDirCheckResult;
use gpui::{SharedString, TextRun};
use std::path::{Path, PathBuf};

/// The dialog the projects view currently shows (`dialog` in the old
/// `ProjectsContent.tsx`), or nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum ProjectDialog {
    /// The remove-project confirmation.
    Remove(RemoveDialogState),
    /// The set-display-name dialog.
    Rename(RenameDialogState),
    /// The copy-project dialog.
    Copy(CopyDialogState),
    /// The create-project dialog (`-create-project.tsx`, ticket #031).
    Create(CreateProjectDialogState),
    /// The standalone backup dialog (`BackupProjectDialog.tsx` opened
    /// without a header from the manage menu's "Make Backup" item).
    Backup(BackupDialogState),
    /// Convert an SDK3 project to VPM without changing the editor.
    LegacyMigration(crate::projects_view::LegacyMigration),
    /// The change-launch-options dialog (`LaunchSettings` opened from the
    /// manage menu's launch-options item).
    LaunchOptions(LaunchOptionsDialogState),
    /// "Unity version {expected} not found" with the Unity Hub escape
    /// hatch (`unity-not-found.tsx`).
    UnityInstall(UnityInstallDialogState),
    /// "Unity {expected} not found but {alternative} found — use it?"
    /// (`unity-alternative-found.tsx`).
    UnityAskRevision(UnityAskRevisionDialogState),
    /// "Select Unity" — several matching installations and no saved pick
    /// (`unity-selector-dialog.tsx`).
    UnitySelector(UnitySelectorDialogState),
    /// The missing-dependency fix-up (`unity-dependency.tsx:100`),
    /// gating the Unity launch and the migration (ticket #031).
    UnityDependency(UnityDependencyDialogState),
}

/// The remove dialog's state.
pub(crate) struct RemoveDialogState {
    /// The project's directory.
    pub(crate) project_path: String,
    /// Whether the project directory exists on disk: the "remove
    /// directory" button is disabled when it is gone.
    pub(crate) is_exists: bool,
    /// Deleting files is always an explicit choice, even after a previous removal.
    pub(crate) trash: bool,
    /// A removal is in flight (either flavor): both buttons disable.
    pub(crate) pending: bool,
    /// The directory-removal failure text, once the removal returned
    /// `DirectoryRemovalFailed` (the retry label replaces the base one).
    pub(crate) directory_removal_error: Option<String>,
}

/// The rename dialog's state.
pub(crate) struct RenameDialogState {
    /// The project's directory.
    pub(crate) project_path: String,
    /// The raw input; starts as the current display name.
    pub(crate) name: String,
    /// The project's current display name (`display_name || name`): the
    /// input initializes to it and Save stays disabled while it is
    /// unchanged or blank.
    pub(crate) initial: String,
    pub(crate) saving: Option<tokio::task::Id>,
}

/// The change-launch-options dialog's state (`LaunchSettings`, the manage
/// menu's launch-options item): the project the dialog edits plus the
/// shared argument-list state machine — the settings screen's dialog
/// carries the same state (the old UI shares the
/// `useUnityArgumentsSettings` hook between the two).
pub(crate) struct LaunchOptionsDialogState {
    /// The project's directory — the save's persistence target.
    pub(crate) project_path: String,
    /// The argument-list state machine (the old hook's context).
    pub(crate) dialog: LaunchArgumentsDialog,
    pub(crate) saving: Option<tokio::task::Id>,
    pub(crate) save_error: Option<&'static str>,
}

impl LaunchOptionsDialogState {
    /// The initial state — the old hook's `useState` initializers:
    /// `customizeCommandline = initialValue != null` and the list starts
    /// at `initialValue ?? defaultUnityArgs`. The `??` fallback is
    /// null-only: an empty custom list still customizes.
    pub(crate) fn new(
        project_path: String,
        initial: Option<Vec<String>>,
        default_args: Vec<String>,
    ) -> Self {
        let customize = initial.is_some();
        let args = initial.unwrap_or_else(|| default_args.clone());
        Self {
            project_path,
            saving: None,
            save_error: None,
            dialog: LaunchArgumentsDialog {
                customize,
                args,
                default_args,
            },
        }
    }
}

/// The copy dialog's state.
pub(crate) struct CopyDialogState {
    /// The source project's directory.
    pub(crate) project_path: String,
    /// The raw name input, trimmed on save.
    pub(crate) name_raw: String,
    /// The parent directory the copy lands in (the dialog's folder picker).
    pub(crate) location: PathBuf,
    /// The asynchronous name check against the location.
    pub(crate) check: NameCheck,
    /// The in-flight copy progress, once Create started it.
    pub(crate) copying: Option<CopyingState>,
    /// The manage-menu entry's navigate-on-success flag (the old
    /// `copyProject(existingPath, navigate?)`).
    pub(crate) navigate_on_success: bool,
}

/// The state of the copy dialog's name check.
pub(crate) enum NameCheck {
    /// The check is running; the dialog shows the spinner hint.
    Checking,
    /// The check completed with the old `checkProjectName` result.
    Done(TauriProjectDirCheckResult),
}

/// The copy progress snapshot fed to the `Progress` widget
/// (`TauriCopyProjectProgress`).
pub(crate) struct CopyingState {
    pub(crate) job: tokio::task::Id,
    /// Files copied so far.
    pub(crate) proceed: usize,
    /// The total file count.
    pub(crate) total: usize,
}

/// The standalone backup dialog's state — `BackupProjectDialog.tsx`'s
/// progress state plus the running operation's handle.
pub(crate) struct BackupDialogState {
    /// The project being backed up.
    pub(crate) project_path: String,
    /// The progress snapshot (the old dialog's `useState` progress).
    pub(crate) progress: BackupProgress,
    /// The running backup operation; the Cancel button cancels it.
    pub(crate) operation: Option<crate::background::TrackedOperation>,
    /// Keep progress and completion scoped to this dialog instance.
    pub(crate) _events: gpui::Task<()>,
}

/// The Unity-install dialog's state.
pub(crate) struct UnityInstallDialogState {
    /// The version the project requests, for the message body.
    pub(crate) expected_version: String,
    /// The requested version's revision number, for the Unity Hub URL
    /// (`None` when the version string does not parse).
    pub(crate) revision: Option<String>,
    /// A re-check is in flight: the button disables and spins.
    pub(crate) rechecking: bool,
    /// The re-check found nothing: the warning message shows.
    pub(crate) not_found: bool,
}

/// The alternative-found dialog's state.
pub(crate) struct UnityAskRevisionDialogState {
    /// The version the project requests.
    pub(crate) expected_version: String,
    /// The installed alternative the dialog offers.
    pub(crate) alternative_version: String,
    /// Whether the requested version was the China one (the offered
    /// alternative is then the international version and vice versa).
    pub(crate) china: bool,
}

/// The semantic color of a copy-dialog hint (`ProjectNameCheckResult`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CopyHintColor {
    /// `text-success`.
    Success,
    /// `text-destructive`.
    Destructive,
    /// `text-warning`.
    Warning,
}

/// The rename dialog's Save rule: the input differs from the current
/// display name and is not blank after trimming.
pub(crate) fn rename_save_enabled(current: &str, input: &str) -> bool {
    input != current && !input.trim().is_empty()
}

/// The copy dialog's Create rule: warnings (compatibility symbols, wide
/// characters) still allow creating; a bad name or a pending check does not.
pub(crate) fn valid_project_name(check: &NameCheck) -> bool {
    matches!(
        check,
        NameCheck::Done(
            TauriProjectDirCheckResult::Ok
                | TauriProjectDirCheckResult::MayCompatibilityProblem
                | TauriProjectDirCheckResult::WideChar
        )
    )
}

/// The copy dialog's name-check hint: `None` while the check runs (the
/// spinner state); otherwise the semantic color and the localized key.
pub(crate) fn copy_name_hint(check: &NameCheck) -> Option<(CopyHintColor, &'static str)> {
    let result = match check {
        NameCheck::Checking => return None,
        NameCheck::Done(result) => result,
    };
    Some(match result {
        TauriProjectDirCheckResult::Ok => {
            (CopyHintColor::Success, "projects:hint:create project ready")
        }
        TauriProjectDirCheckResult::InvalidNameForFolderName => (
            CopyHintColor::Destructive,
            "projects:hint:invalid project name",
        ),
        TauriProjectDirCheckResult::MayCompatibilityProblem => (
            CopyHintColor::Warning,
            "projects:hint:warn symbol in project name",
        ),
        TauriProjectDirCheckResult::WideChar => (
            CopyHintColor::Warning,
            "projects:hint:warn multibyte char in project name",
        ),
        TauriProjectDirCheckResult::AlreadyExists => (
            CopyHintColor::Destructive,
            "projects:hint:project already exists",
        ),
    })
}

/// The Unity selector dialog's state (`unity-selector-dialog.tsx`).
pub(crate) struct UnitySelectorDialogState {
    pub project_path: String,
    /// The matching installations — the radio rows render `{version}
    /// ({path})`.
    pub installations: Vec<UnityInstallation>,
    pub selected: Option<String>,
    pub keep_using: bool,
}

/// The old `openUnityWith`'s selection tail: the picked installation's
/// `(path, version)` — the old `?? [selected.unityPath, null]` fallback
/// can't trigger because the radio list is built from the same list.
pub(crate) fn unity_selector_launch(
    installations: &[UnityInstallation],
    selected: Option<&str>,
) -> Option<(String, Option<String>)> {
    let selected = selected?;
    Some(
        match installations
            .iter()
            .find(|installation| installation.path == selected)
        {
            Some(installation) => (
                installation.path.clone(),
                Some(installation.version.clone()),
            ),
            None => (selected.to_string(), None),
        },
    )
}

/// The localized rich text's raw parts — the plain text and its covering
/// runs — with the theme's inline styling (the old `tc()` components).
pub(crate) fn rich_parts(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &str,
    values: &Values,
) -> (SharedString, Vec<TextRun>) {
    let style = RichStyle {
        base_color: theme.colors.foreground.into(),
        chip_background: theme.colors.secondary.into(),
        chip_foreground: theme.colors.secondary_foreground.into(),
        ..Default::default()
    };
    let (text, runs) = style.styled_parts(&locales.translate_rich(language, key, values));
    (text.into(), runs)
}

/// The last path component — the old `nameFromPath`.
pub(crate) fn name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The parent directory — the old `directoryFromPath`.
pub(crate) fn directory_from_path(path: &str) -> PathBuf {
    Path::new(path)
        .parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcom_core::project_name::TauriProjectDirCheckResult;

    /// The rename dialog's Save button: disabled while the input equals the
    /// project's current display name (`display_name || name`) or trims to
    /// empty — `SetProjectDisplayNameDialog.tsx`'s `disabled` rule.
    #[test]
    fn rename_save_button_rules() {
        // The input still matches the current name: nothing to save.
        assert!(!rename_save_enabled("MyWorld", "MyWorld"));
        // An emptied input saves nothing (Reset covers clearing).
        assert!(!rename_save_enabled("MyWorld", ""));
        assert!(!rename_save_enabled("MyWorld", "   "));
        // A changed, non-blank name saves.
        assert!(rename_save_enabled("MyWorld", "My Cool World"));
        // The comparison is against the raw input, not its trimmed form:
        // trailing whitespace still differs from the current name and saves
        // (the mutation trims).
        assert!(rename_save_enabled("MyWorld", "MyWorld "));
    }

    /// The copy dialog's Create button: disabled while the name check is
    /// running or the name is bad (already exists / invalid folder name);
    /// warnings still allow creating — `-copy-project.tsx`'s
    /// `canCreateProject`.
    #[test]
    fn copy_create_button_rules() {
        assert!(
            !valid_project_name(&NameCheck::Checking),
            "creating while the check is pending is disabled"
        );
        assert!(valid_project_name(&NameCheck::Done(
            TauriProjectDirCheckResult::Ok
        )));
        assert!(valid_project_name(&NameCheck::Done(
            TauriProjectDirCheckResult::MayCompatibilityProblem
        )));
        assert!(valid_project_name(&NameCheck::Done(
            TauriProjectDirCheckResult::WideChar
        )));
        assert!(!valid_project_name(&NameCheck::Done(
            TauriProjectDirCheckResult::AlreadyExists
        )));
        assert!(!valid_project_name(&NameCheck::Done(
            TauriProjectDirCheckResult::InvalidNameForFolderName
        )));
    }

    /// The copy dialog's name-check hint: the checking state renders the
    /// spinner (no text); every result renders its localized hint in the
    /// old UI's semantic color — `ProjectNameCheckResult`.
    #[test]
    fn copy_name_check_hint_mapping() {
        assert!(copy_name_hint(&NameCheck::Checking).is_none());

        let ok = copy_name_hint(&NameCheck::Done(TauriProjectDirCheckResult::Ok)).unwrap();
        assert_eq!(ok.0, CopyHintColor::Success);
        assert_eq!(ok.1, "projects:hint:create project ready");

        let invalid = copy_name_hint(&NameCheck::Done(
            TauriProjectDirCheckResult::InvalidNameForFolderName,
        ))
        .unwrap();
        assert_eq!(invalid.0, CopyHintColor::Destructive);
        assert_eq!(invalid.1, "projects:hint:invalid project name");

        let symbol = copy_name_hint(&NameCheck::Done(
            TauriProjectDirCheckResult::MayCompatibilityProblem,
        ))
        .unwrap();
        assert_eq!(symbol.0, CopyHintColor::Warning);
        assert_eq!(symbol.1, "projects:hint:warn symbol in project name");

        let wide = copy_name_hint(&NameCheck::Done(TauriProjectDirCheckResult::WideChar)).unwrap();
        assert_eq!(wide.0, CopyHintColor::Warning);
        assert_eq!(wide.1, "projects:hint:warn multibyte char in project name");

        let exists =
            copy_name_hint(&NameCheck::Done(TauriProjectDirCheckResult::AlreadyExists)).unwrap();
        assert_eq!(exists.0, CopyHintColor::Destructive);
        assert_eq!(exists.1, "projects:hint:project already exists");
    }

    /// The Unity selector's launch tuple — the old `openUnityWith`'s
    /// `find(...) ?? [path, null]` shape.
    #[test]
    fn unity_selector_launch_rules() {
        let installations = vec![
            UnityInstallation {
                path: "/opt/unity/a".to_string(),
                version: "2022.3.6f1".to_string(),
                from_hub: true,
            },
            UnityInstallation {
                path: "/opt/unity/b".to_string(),
                version: "2022.4.0f1".to_string(),
                from_hub: false,
            },
        ];
        assert_eq!(
            unity_selector_launch(&installations, Some("/opt/unity/b")).unwrap(),
            ("/opt/unity/b".to_string(), Some("2022.4.0f1".to_string()))
        );
        assert!(unity_selector_launch(&installations, None).is_none());
    }

    /// The change-launch-options dialog's initial state — the old
    /// `useUnityArgumentsSettings` hook's `useState` initializers
    /// (`unity-arguments-settings.tsx`): `customizeCommandline =
    /// initialValue != null` and the list starts at `initialValue ??
    /// defaultUnityArgs`. An empty custom list still customizes — the
    /// `??` fallback is null-only.
    #[test]
    fn launch_options_initial_state_follows_the_old_hook() {
        let defaults = vec!["-nographics".to_string()];
        let path = "/home/tester/Projects/MyWorld".to_string();

        // No custom args saved: the default view, the defaults listed.
        let state = LaunchOptionsDialogState::new(path.clone(), None, defaults.clone());
        assert!(!state.dialog.customize, "no custom args: not customizing");
        assert_eq!(state.dialog.displayed(), defaults.as_slice());
        assert_eq!(state.dialog.current_value(), None);

        // Custom args saved: the editable list starts at them.
        let state = LaunchOptionsDialogState::new(
            path.clone(),
            Some(vec!["-batchmode".to_string()]),
            defaults.clone(),
        );
        assert!(state.dialog.customize, "custom args: customizing");
        assert_eq!(
            state.dialog.displayed(),
            ["-batchmode".to_string()].as_slice()
        );

        // An empty custom list still customizes (the `??` fallback is
        // null-only) — the empty-list branch renders.
        let state = LaunchOptionsDialogState::new(path, Some(vec![]), defaults);
        assert!(state.dialog.customize);
        assert!(state.dialog.args.is_empty());
    }
}
