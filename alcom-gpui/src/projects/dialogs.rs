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
    manage::{render::recheck_spinner, standalone::BackupProgress},
    projects::create::{CreatePhase, CreateProjectDialogState, create_content},
    projects::icons::{Icon, svg_bytes},
    projects::search_field::FocusedFieldElement,
    projects::unity::UnityInstallation,
    projects::unity_dependency::{UnityDependencyDialogState, unity_dependency_content},
    projects_view::ProjectsView,
    settings::LaunchArgumentsDialog,
    theme::Theme,
    view_actions::{on_view_action, on_view_open_change},
    widgets::{
        button::{Button, ButtonVariant},
        dialog::Dialog,
        form::{Checkbox, Label, RadioItem},
        input::Input,
        progress::Progress,
        reorder::reorder_icon_button,
    },
};
use alcom_core::{
    project_name::TauriProjectDirCheckResult, unity_dependency::MissingUnityDependency,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FocusHandle, Pixels, Rgba, SharedString,
    Stateful, StyledText, TextRun, TimedTransformation, Transformation, Window, div, prelude::*,
    px, rgb, svg,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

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

impl ProjectDialog {
    /// The dialog's localized title (`DialogTitle` in the old UI).
    pub(crate) fn title(&self) -> &'static str {
        match self {
            Self::Remove(_) => "projects:remove project",
            Self::Rename(_) => "projects:set project display name",
            Self::Copy(_) => "projects:dialog:copy project",
            Self::Create(_) => "projects:create new project",
            Self::Backup(_) => "projects:dialog:backup header",
            Self::LegacyMigration(_) => "projects:dialog:vpm migrate header",
            Self::LaunchOptions(_) => "projects:dialog:launch options",
            Self::UnityInstall(_) => "projects:dialog:unity not found",
            Self::UnitySelector(_) => "projects:dialog:select unity header",
            Self::UnityDependency(state) => match &state.missing {
                MissingUnityDependency::Rosetta => "projects:dialog:rosetta required",
                MissingUnityDependency::Libxml2 { .. } => "projects:dialog:libxml2 required",
            },
            Self::UnityAskRevision(state) => {
                if state.china {
                    "projects:dialog:unity not found but china found"
                } else {
                    "projects:dialog:unity not found but international found"
                }
            }
        }
    }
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
    /// A rename mutation is in flight.
    pub(crate) pending: bool,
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
    pub(crate) check: CopyNameCheck,
    /// The in-flight copy progress, once Create started it.
    pub(crate) copying: Option<CopyingState>,
    /// The manage-menu entry's navigate-on-success flag (the old
    /// `copyProject(existingPath, navigate?)`).
    pub(crate) navigate_on_success: bool,
}

/// The state of the copy dialog's name check.
pub(crate) enum CopyNameCheck {
    /// The check is running; the dialog shows the spinner hint.
    Checking,
    /// The check completed with the old `checkProjectName` result.
    Done(TauriProjectDirCheckResult),
}

/// The copy progress snapshot fed to the `Progress` widget
/// (`TauriCopyProjectProgress`).
pub(crate) struct CopyingState {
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

/// The remove dialog's directory-button disabled rule: gone or pending.
pub(crate) fn remove_dir_button_disabled(is_exists: bool, pending: bool) -> bool {
    !is_exists || pending
}

/// The remove dialog's directory-button label: the retry text while a
/// directory-removal error is displayed and no retry is in flight.
pub(crate) fn remove_dir_button_label(has_error: bool, pending: bool) -> &'static str {
    if has_error && !pending {
        "projects:button:retry remove directory"
    } else {
        "projects:button:remove directory"
    }
}

/// The copy dialog's Create rule: warnings (compatibility symbols, wide
/// characters) still allow creating; a bad name or a pending check does not.
pub(crate) fn copy_create_enabled(check: &CopyNameCheck) -> bool {
    matches!(
        check,
        CopyNameCheck::Done(
            TauriProjectDirCheckResult::Ok
                | TauriProjectDirCheckResult::MayCompatibilityProblem
                | TauriProjectDirCheckResult::WideChar
        )
    )
}

/// The copy dialog's name-check hint: `None` while the check runs (the
/// spinner state); otherwise the semantic color and the localized key.
pub(crate) fn copy_name_hint(check: &CopyNameCheck) -> Option<(CopyHintColor, &'static str)> {
    let result = match check {
        CopyNameCheck::Checking => return None,
        CopyNameCheck::Done(result) => result,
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

// ── Content builders ─────────────────────────────────────────────────────

/// Builds the dialog the view holds: the kit dialog shell with the
/// localized title and the variant's content. The old dialogs register no
/// `onOpenChange` — Escape and outside clicks do nothing — so no close
/// handler is wired. The old `DialogBodyElement` caps the panel at
/// `calc(100dvh - 32px)` with `overflow-y-auto`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    window: &mut Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    dialog: &mut ProjectDialog,
    dialog_field: Option<&FocusHandle>,
    launch_arg_fields: &[FocusHandle],
    cx: &mut Context<ProjectsView>,
) -> Option<Stateful<Div>> {
    let max_height = px((window.viewport_size().height.as_f32() - 32.0).max(0.0));
    let title = match dialog {
        // The copy dialogs' title interpolates the source project's name.
        ProjectDialog::Copy(state) => locales
            .t(
                language,
                "projects:dialog:copy project",
                &Values::new().var("name", name_from_path(&state.project_path)),
            )
            .into_owned(),
        // The create dialog's title switches with the phase: the
        // missing-Unity-packages sub-dialog carries its own destructive
        // title (the old `askClosing` dialog).
        ProjectDialog::Create(state) => match &state.phase {
            CreatePhase::MissingUnityPackages { .. } => locales
                .t(
                    language,
                    "projects:dialog:missing unitypackages",
                    &Values::new(),
                )
                .into_owned(),
            _ => locales
                .t(language, "projects:create new project", &Values::new())
                .into_owned(),
        },
        _ => locales
            .t(language, dialog.title(), &Values::new())
            .into_owned(),
    };
    let builder = match dialog {
        ProjectDialog::LegacyMigration(_) => return None,
        ProjectDialog::Remove(state) => Dialog::new("alcom-projects-remove", title)
            .content(remove_content(theme, locales, language, state, cx)),
        ProjectDialog::Rename(state) => Dialog::new("alcom-projects-rename", title).content(
            rename_content(theme, locales, language, state, dialog_field, cx),
        ),
        ProjectDialog::Copy(state) => Dialog::new("alcom-projects-copy", title).content(
            copy_content(theme, locales, language, state, dialog_field, cx),
        ),
        ProjectDialog::Create(state) => {
            let mut builder = Dialog::new("alcom-projects-create", title).content(create_content(
                theme,
                locales,
                language,
                state,
                dialog_field,
                cx,
            ));
            if let CreatePhase::MissingUnityPackages { .. } = &state.phase {
                // The old `DialogTitle className="text-destructive"` with the
                // inline `CircleAlert size-6` icon.
                builder = builder
                    .title_color(theme.colors.destructive)
                    .title_leading(svg_icon(
                        Icon::CircleAlert,
                        theme.colors.destructive,
                        theme.spacing.sp_6,
                    ));
            }
            builder
        }
        ProjectDialog::Backup(state) => Dialog::new("alcom-projects-backup", title)
            .content(backup_content(theme, locales, language, state, cx)),
        ProjectDialog::LaunchOptions(state) => {
            // The old dialog caps the scrollable content (heading +
            // argument list) at `max-h-[50dvh]` inside the panel.
            let content_max = px((window.viewport_size().height.as_f32() * 0.5).max(0.0));
            Dialog::new("alcom-projects-launch-options", title).content(launch_options_content(
                theme,
                locales,
                language,
                state,
                launch_arg_fields,
                content_max,
                cx,
            ))
        }
        ProjectDialog::UnityInstall(state) => Dialog::new("alcom-projects-unity-install", title)
            .content(unity_install_content(theme, locales, language, state, cx)),
        ProjectDialog::UnityAskRevision(state) => {
            Dialog::new("alcom-projects-unity-ask-revision", title).content(
                unity_ask_revision_content(theme, locales, language, state, cx),
            )
        }
        ProjectDialog::UnitySelector(state) => Dialog::new("alcom-projects-unity-selector", title)
            .content(unity_selector_content(theme, locales, language, state, cx)),
        ProjectDialog::UnityDependency(state) => {
            Dialog::new("alcom-projects-unity-dependency", title).content(unity_dependency_content(
                theme, locales, language, state, cx,
            ))
        }
    };
    builder.open(true).max_height(max_height).build(theme)
}

/// The remove dialog (`RemoveProjectDialog.tsx`): the pending message, the
/// directory-removal failure with its raw error text, or the confirmation
/// warning — plus the Cancel / Remove-from-list / Remove-directory footer.
pub(crate) fn remove_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &RemoveDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let name = name_from_path(&state.project_path);
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    let body = if state.pending {
        paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:dialog:removing project...",
                &Values::new().var("name", name.clone()),
            ),
        )
    } else if let Some(message) = &state.directory_removal_error {
        div()
            .flex()
            .flex_col()
            .child(paragraph(
                theme,
                rich(
                    theme,
                    locales,
                    language,
                    "projects:dialog:remove directory failed description",
                    &Values::new().var("name", name.clone()),
                ),
            ))
            .child(
                // The old `mt-2 text-sm text-muted-foreground break-all`.
                div()
                    .mt(spacing.sp_2)
                    .text_size(theme.typography.sm)
                    .text_color(colors.muted_foreground)
                    .whitespace_normal()
                    .child(message.clone()),
            )
    } else {
        paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:dialog:warn removing project",
                &Values::new().var("name", name),
            ),
        )
    };

    let footer = footer_row(
        theme,
        vec![
            Button::new("alcom-projects-remove-cancel", t("general:button:cancel"))
                .disabled(state.pending)
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.dialog = None;
                    cx.notify();
                }))
                .build(theme),
            Button::new(
                "alcom-projects-remove-list",
                t("projects:button:remove from list"),
            )
            .px(spacing.sp_2, spacing.sp_2)
            .disabled(state.pending)
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.remove_from_list(false, cx);
            }))
            .build(theme),
            Button::new(
                "alcom-projects-remove-directory",
                t(remove_dir_button_label(
                    state.directory_removal_error.is_some(),
                    state.pending,
                )),
            )
            .variant(ButtonVariant::Destructive)
            .px(spacing.sp_2, spacing.sp_2)
            .disabled(remove_dir_button_disabled(state.is_exists, state.pending))
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.remove_from_list(true, cx);
            }))
            .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

/// The set-display-name dialog (`SetProjectDisplayNameDialog.tsx`): the
/// warning, the Name label + input (the view focuses it on open — the old
/// `autoFocus`), and the Cancel / Reset / Save footer.
pub(crate) fn rename_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &RenameDialogState,
    dialog_field: Option<&FocusHandle>,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    let name_input = Input::new("alcom-projects-rename-name", state.name.clone())
        .placeholder(name_from_path(&state.project_path))
        .disabled(state.pending);
    let body = div()
        .flex()
        .flex_col()
        .child(paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:warn set project display name",
                &Values::new(),
            ),
        ))
        .child(
            // The old `grid gap-2 pt-4` label + input.
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_2)
                .pt(spacing.sp_4)
                .child(Label::new(t("general:name")).build(theme))
                .child(focused_name_field(name_input, theme, dialog_field, cx)),
        );

    let footer = footer_row(
        theme,
        vec![
            Button::new("alcom-projects-rename-cancel", t("general:button:cancel"))
                .disabled(state.pending)
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.dialog = None;
                    cx.notify();
                }))
                .build(theme),
            Button::new("alcom-projects-rename-reset", t("general:button:reset"))
                .variant(ButtonVariant::Secondary)
                .disabled(state.pending)
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.rename_reset(cx);
                }))
                .build(theme),
            Button::new("alcom-projects-rename-save", t("general:button:save"))
                .disabled(!rename_save_enabled(&state.initial, &state.name) || state.pending)
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.rename_save(cx);
                }))
                .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

/// The change-launch-options dialog (`LaunchSettings`, the manage menu's
/// item): the command-line-arguments heading, the customize/default
/// toggle, the editable (or disabled-default) argument list with the old
/// `ReorderableList`'s per-row buttons, and the Cancel / Save footer.
/// Save disables while any customized argument is empty; Cancel closes
/// without persisting; Save closes and then writes the list through the
/// core (the old flow's unawaited tail).
pub(crate) fn launch_options_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &LaunchOptionsDialogState,
    arg_fields: &[FocusHandle],
    content_max: Pixels,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // The old `h3 text-lg` heading.
    let heading = div()
        .text_size(theme.typography.lg)
        .child(t("projects:dialog:command-line arguments"));

    // The customize/default toggle — the old two-branch Button. Toggling
    // keeps the list state (the old `useState` persists across the toggle).
    let customize = state.dialog.customize;
    let toggle = Button::new(
        "alcom-projects-launch-options-toggle",
        t(if customize {
            "projects:dialog:use default command line arguments"
        } else {
            "projects:dialog:customize command line arguments"
        }),
    )
    .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
        if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog {
            state.dialog.customize = !state.dialog.customize;
        }
        cx.notify();
    }))
    .build(theme);

    let displayed = state.dialog.displayed().to_vec();
    let list = if customize {
        // The old empty-list branch: the hint plus the Add button (the
        // `m-2` wrapper), which appends an empty argument.
        let list = if displayed.is_empty() {
            div()
                .child(t("projects:empty command line arguments"))
                .child(
                    div().m(spacing.sp_2).child(
                        Button::new("alcom-projects-launch-options-add", t("general:button:add"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                                if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog
                                {
                                    state.dialog.args.push(String::new());
                                }
                                cx.notify();
                            }))
                            .build(theme),
                    ),
                )
        } else {
            // The old `table w-full my-2` of argument rows.
            let mut rows = div().flex().flex_col();
            for (index, arg) in displayed.iter().enumerate() {
                rows = rows.child(launch_option_row(
                    theme,
                    index,
                    arg,
                    arg_fields.get(index),
                    displayed.len(),
                    cx,
                ));
            }
            div().my(spacing.sp_2).child(rows)
        };
        // The reset row: the Reset button plus the error message (the old
        // `flex gap-1 m-1` row — the message renders even when empty).
        let reset = Button::new(
            "alcom-projects-launch-options-reset",
            t("general:button:reset"),
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
            if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog {
                state.dialog.args = state.dialog.default_args.clone();
            }
            cx.notify();
        }))
        .build(theme);
        let error = state.dialog.error_key().map(t).unwrap_or_default();
        list.child(
            div()
                .flex()
                .flex_row()
                .gap(spacing.sp_1)
                .m(spacing.sp_1)
                .items_center()
                .child(reset)
                .child(
                    div()
                        .text_color(colors.destructive)
                        .whitespace_normal()
                        .child(error),
                ),
        )
    } else {
        // The default view: the disabled list of the environment's
        // defaults — the old `ReorderableList disabled` renders the row
        // buttons disabled alongside the disabled inputs.
        let mut rows = div().flex().flex_col();
        for (index, arg) in displayed.iter().enumerate() {
            rows = rows.child(launch_option_default_row(theme, index, arg));
        }
        div().my(spacing.sp_2).child(rows)
    };

    // The old `max-h-[50dvh] overflow-y-auto` wrapper around the heading
    // and the argument list. The scroll setters live on the stateful
    // element, so the wrapper carries an id.
    let body = div()
        .id("alcom-projects-launch-options-scroll")
        .max_h(content_max)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .child(heading)
        .child(toggle)
        .child(list);

    let footer = footer_row(
        theme,
        vec![
            // The old LaunchSettings' Cancel is the destructive variant.
            Button::new(
                "alcom-projects-launch-options-cancel",
                t("general:button:cancel"),
            )
            .variant(ButtonVariant::Destructive)
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.launch_options_cancel(cx);
            }))
            .build(theme),
            Button::new(
                "alcom-projects-launch-options-save",
                t("general:button:save"),
            )
            .disabled(state.dialog.error_key().is_some())
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.launch_options_save(cx);
            }))
            .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

/// One editable argument row: the full-width input plus the
/// `ReorderableList` buttons — `CirclePlus` inserts an empty argument
/// after, `CircleMinus` removes, the arrows swap. The add/remove icons
/// carry the old UI's raw CSS colors (`color={"green"}` /
/// `color={"red"}`, `ReorderableList.tsx`) — the old UI does not
/// tokenize them, so neither does this row.
#[allow(clippy::too_many_arguments)]
fn launch_option_row(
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
        SharedString::from(format!("alcom-projects-launch-option-{index}")),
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
                    format!("alcom-projects-launch-option-add-{index}"),
                    Icon::CirclePlus,
                    green,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog
                            && index < state.dialog.args.len()
                        {
                            let insert_at = (index + 1).min(state.dialog.args.len());
                            state.dialog.args.insert(insert_at, String::new());
                        }
                        cx.notify();
                    }),
                ))
                // The old `size-5` (20px) remove icon, red.
                .child(reorder_icon_button(
                    format!("alcom-projects-launch-option-remove-{index}"),
                    Icon::CircleMinus,
                    red,
                    px(20.0),
                    false,
                    theme,
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog
                            && index < state.dialog.args.len()
                        {
                            state.dialog.args.remove(index);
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
                                format!("alcom-projects-launch-option-up-{index}"),
                                Icon::ArrowUp,
                                theme.colors.foreground,
                                px(10.0),
                                index == 0,
                                theme,
                                cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                    if let Some(ProjectDialog::LaunchOptions(state)) =
                                        &mut this.dialog
                                        && index > 0
                                        && index < state.dialog.args.len()
                                    {
                                        state.dialog.args.swap(index, index - 1);
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(reorder_icon_button(
                            format!("alcom-projects-launch-option-down-{index}"),
                            Icon::ArrowDown,
                            theme.colors.foreground,
                            px(10.0),
                            index + 1 >= len,
                            theme,
                            cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                if let Some(ProjectDialog::LaunchOptions(state)) = &mut this.dialog
                                    && index + 1 < state.dialog.args.len()
                                {
                                    state.dialog.args.swap(index, index + 1);
                                }
                                cx.notify();
                            }),
                        )),
                ),
        )
}

/// One default-view row: the disabled input plus the disabled button
/// column (the old `ReorderableList disabled` renders the buttons inert).
fn launch_option_default_row(theme: &Theme, index: usize, value: &str) -> Div {
    let spacing = &theme.spacing;
    let name = SharedString::from(format!("alcom-projects-launch-option-default-{index}"));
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
                    format!("alcom-projects-launch-option-default-add-{index}"),
                    Icon::CirclePlus,
                    green,
                    px(20.0),
                ))
                .child(disabled_button(
                    format!("alcom-projects-launch-option-default-remove-{index}"),
                    Icon::CircleMinus,
                    red,
                    px(20.0),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(disabled_button(
                            format!("alcom-projects-launch-option-default-up-{index}"),
                            Icon::ArrowUp,
                            theme.colors.foreground,
                            px(10.0),
                        ))
                        .child(disabled_button(
                            format!("alcom-projects-launch-option-default-down-{index}"),
                            Icon::ArrowDown,
                            theme.colors.foreground,
                            px(10.0),
                        )),
                ),
        )
}

/// The copy dialogs (`-copy-project.tsx`): the name dialog (name input,
/// location row, path hint, name-check result) or — once Create fired —
/// the copying dialog (progress + "do not close" + a disabled Cancel).
pub(crate) fn copy_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &CopyDialogState,
    dialog_field: Option<&FocusHandle>,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    if let Some(copying) = &state.copying {
        // The old `CopyingDialog`.
        let body = div()
            .flex()
            .flex_col()
            .child(paragraph(
                theme,
                rich(
                    theme,
                    locales,
                    language,
                    "projects:dialog:copying...",
                    &Values::new(),
                ),
            ))
            .child(paragraph(
                theme,
                rich(
                    theme,
                    locales,
                    language,
                    "projects:dialog:proceed k/n",
                    &Values::new()
                        .var("count", copying.proceed as i64)
                        .var("total", copying.total as i64),
                ),
            ))
            .child(
                Progress::new("alcom-projects-copy-progress")
                    .value(copying.proceed as f64)
                    .max(copying.total.max(1) as f64)
                    .build(theme),
            )
            .child(paragraph(
                theme,
                rich(
                    theme,
                    locales,
                    language,
                    "projects:do not close",
                    &Values::new(),
                ),
            ));
        let footer = footer_row(
            theme,
            vec![
                // The old Cancel stays disabled while the copy runs.
                Button::new("alcom-projects-copy-cancel", t("general:button:cancel"))
                    .disabled(true)
                    .build(theme),
            ],
        );
        return content_shell(theme, body, footer);
    }

    let name_input = Input::new("alcom-projects-copy-name", state.name_raw.clone());
    let location_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_1)
        .child(
            // The old `flex-auto` disabled input.
            Input::new(
                "alcom-projects-copy-location",
                state.location.to_string_lossy().to_string(),
            )
            .disabled(true)
            .build(theme)
            .flex_1(),
        )
        .child(
            // The old `flex-none px-4` Select button — the directory
            // picker (`utilPickDirectory`); the picked path replaces the
            // location and re-runs the name check.
            Button::new("alcom-projects-copy-select", t("general:button:select"))
                .px(spacing.sp_4, spacing.sp_4)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.pick_copy_location(cx);
                }))
                .build(theme)
                .flex_shrink_0(),
        );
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
    // semantic hint once the check lands.
    let check = match &state.check {
        CopyNameCheck::Checking => div().flex().items_center().child(spinner(
            Icon::RefreshCw,
            colors.foreground,
            spacing.sp_5,
            "alcom-projects-copy-checking",
        )),
        CopyNameCheck::Done(_) => {
            let (color, key) = copy_name_hint(&state.check).expect("a done check has a hint");
            div()
                .text_size(theme.typography.sm)
                .whitespace_normal()
                .text_color(match color {
                    CopyHintColor::Success => colors.success,
                    CopyHintColor::Destructive => colors.destructive,
                    CopyHintColor::Warning => colors.warning,
                })
                .child(t(key))
        }
    };

    // The old `VStack`: `flex w-full flex-col gap-3`.
    let body = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(spacing.sp_3)
        .child(focused_name_field(name_input, theme, dialog_field, cx))
        .child(location_row)
        .child(hint)
        .child(check);
    let footer = footer_row(
        theme,
        vec![
            Button::new("alcom-projects-copy-cancel", t("general:button:cancel"))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.dialog = None;
                    cx.notify();
                }))
                .build(theme),
            Button::new("alcom-projects-copy-create", t("projects:button:create"))
                .disabled(!copy_create_enabled(&state.check))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.copy_create(cx);
                }))
                .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

/// The standalone backup dialog's content (`BackupProjectDialog.tsx`
/// opened without a header): the creating-backup message, the proceed
/// k/n line, the last progress line, the progress bar, and the Cancel
/// footer (the old standalone dialog keeps its Cancel enabled).
fn backup_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &BackupDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    // The old bare `<div>` body — the migration flow maps the same
    // component to a `gap-2` column.
    let body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing.sp_2)
        .child(paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:dialog:creating backup of...",
                &Values::new().var("name", name_from_path(&state.project_path)),
            ),
        ))
        .child(paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:dialog:proceed k/n",
                &Values::new()
                    .var("count", state.progress.proceed as i64)
                    .var("total", state.progress.total as i64),
            ),
        ))
        // The old `overflow-hidden w-full whitespace-pre` last-proceed
        // line: one line, clipped when longer than the dialog.
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(state.progress.last_proceed_line().to_string()),
        )
        .child(
            Progress::new("alcom-projects-backup-progress")
                .value(state.progress.proceed as f64)
                .max(state.progress.total as f64)
                .build(theme),
        );
    let footer = footer_row(
        theme,
        vec![
            // The old standalone dialog keeps its Cancel enabled.
            Button::new("alcom-projects-backup-cancel", t("general:button:cancel"))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.cancel_backup_dialog(cx);
                }))
                .build(theme),
        ],
    );
    content_shell(theme, body, footer)
}

/// The Unity-install dialog (`UnityInstallWindow` in `open-unity.tsx`):
/// the not-found message, the still-not-found warning after a failed
/// re-check, and the Open-Unity-Hub / Check-Installation / Close footer.
pub(crate) fn unity_install_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &UnityInstallDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let unity = || Values::new().var("unity", state.expected_version.clone());

    let mut body = div().flex().flex_col().child(paragraph(
        theme,
        rich(
            theme,
            locales,
            language,
            "projects:dialog:unity version of the project not found",
            &unity(),
        ),
    ));
    if state.not_found {
        // The old `WarningMessage`: the warning icon beside a `text-sm`
        // paragraph, `mt-2` below the message.
        body = body.child(
            div()
                .mt(spacing.sp_2)
                .flex()
                .flex_row()
                .gap(spacing.sp_2)
                .child(div().flex_shrink_0().child(svg_icon(
                    Icon::CircleAlert,
                    colors.warning,
                    spacing.sp_5,
                )))
                .child(
                    div()
                        .text_size(theme.typography.sm)
                        .whitespace_normal()
                        .child(rich(
                            theme,
                            locales,
                            language,
                            "projects:dialog:unity still not found",
                            &unity(),
                        )),
                ),
        );
    }

    // The old `{rechecking && <LoaderCircle …/>}` — the spinner icon only
    // exists while the re-check runs.
    let recheck_button = Button::new(
        "alcom-projects-unity-install-recheck",
        t("general:button:check installation"),
    )
    .disabled(state.rechecking)
    .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
        this.unity_install_recheck(cx);
    }));
    let recheck_button = if state.rechecking {
        recheck_button.icon(recheck_spinner(theme))
    } else {
        recheck_button
    };

    let footer = footer_row(
        theme,
        vec![
            Button::new(
                "alcom-projects-unity-install-hub",
                t("projects:dialog:open unity hub"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.unity_install_open_hub(cx);
            }))
            .build(theme),
            recheck_button.build(theme),
            Button::new(
                "alcom-projects-unity-install-close",
                t("general:button:close"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.unity_install_close(cx);
            }))
            .build(theme)
            // The old Close button carries `mr-1`.
            .mr(spacing.sp_1),
        ],
    );

    content_shell(theme, body, footer)
}

/// The alternative-found dialog (`AskForChinaRevision` /
/// `AskForInternationalRevision`): the found-alternative message and the
/// Use-it / Close footer.
pub(crate) fn unity_ask_revision_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &UnityAskRevisionDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let (body_key, alt_key, use_key) = if state.china {
        (
            "projects:dialog:unity version of the project not found but china found",
            "chinaUnity",
            "projects:dialog:use china version",
        )
    } else {
        (
            "projects:dialog:unity version of the project not found but international found",
            "internationalUnity",
            "projects:dialog:use international version",
        )
    };

    let body = div().flex().flex_col().child(paragraph(
        theme,
        rich(
            theme,
            locales,
            language,
            body_key,
            &Values::new()
                .var("expectedUnity", state.expected_version.clone())
                .var(alt_key, state.alternative_version.clone()),
        ),
    ));
    let footer = footer_row(
        theme,
        vec![
            Button::new("alcom-projects-unity-ask-use", t(use_key))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.unity_ask_revision_choose(true, cx);
                }))
                .build(theme),
            Button::new("alcom-projects-unity-ask-close", t("general:button:close"))
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.unity_ask_revision_choose(false, cx);
                }))
                .build(theme)
                .mr(spacing.sp_1),
        ],
    );

    content_shell(theme, body, footer)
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

/// The Unity selector dialog: the multiple-installations notice, the
/// "keep using this version" checkbox, one radio row per installation
/// (`{version} ({path})`), and the Cancel / Continue footer — Continue
/// disabled until a pick.
pub(crate) fn unity_selector_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &UnitySelectorDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();

    // The old `block my-2` span around the `flex items-center gap-2 p-2`
    // checkbox label.
    let keep_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_2)
        .p(spacing.sp_2)
        .my(spacing.sp_2)
        .child(
            Checkbox::new("alcom-projects-unity-selector-keep", state.keep_using)
                .on_change(on_view_open_change(&weak, |checked, view, cx| {
                    if let Some(ProjectDialog::UnitySelector(state)) = &mut view.dialog {
                        state.keep_using = checked;
                    }
                    cx.notify();
                }))
                .build(theme),
        )
        .child(Label::new(t("projects:dialog:keep using this version")).build(theme));

    // The old `RadioGroup` (`grid gap-3`) with its `flex items-center
    // gap-2` rows.
    let rows = state.installations.iter().map(|installation| {
        let path = installation.path.clone();
        let select_path = path.clone();
        let version = installation.version.clone();
        let selected = state.selected.as_deref() == Some(path.as_str());
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(spacing.sp_2)
            .child(
                RadioItem::new(format!("alcom-projects-unity-selector-{path}"), selected)
                    .on_select(on_view_action(&weak, move |view, cx| {
                        if let Some(ProjectDialog::UnitySelector(state)) = &mut view.dialog {
                            state.selected = Some(select_path.clone());
                        }
                        cx.notify();
                    }))
                    .build(theme),
            )
            .child(Label::new(format!("{version} ({path})")).build(theme))
            .into_any_element()
    });

    let body = div()
        .flex()
        .flex_col()
        .child(paragraph(
            theme,
            rich(
                theme,
                locales,
                language,
                "projects:dialog:multiple unity found",
                &Values::new(),
            ),
        ))
        .child(keep_row)
        .child(div().flex().flex_col().gap(spacing.sp_3).children(rows));

    let footer = footer_row(
        theme,
        vec![
            Button::new(
                "alcom-projects-unity-selector-cancel",
                t("general:button:cancel"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.dialog = None;
                // The old tail runs even on cancel: the status queries
                // invalidate, the list refetches 3s later.
                this.finish_open_unity(cx);
            }))
            .build(theme),
            Button::new(
                "alcom-projects-unity-selector-continue",
                t("general:button:continue"),
            )
            .disabled(state.selected.is_none())
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.unity_selector_continue(cx);
            }))
            .build(theme),
        ],
    );

    content_shell(theme, body, footer)
}

/// The dialog's body + footer inside the panel's `gap-4` flow. The body
/// may be a plain `Div` or a stateful scroll wrapper (`Stateful<Div>`).
pub(crate) fn content_shell(theme: &Theme, body: impl gpui::IntoElement, footer: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing.sp_4)
        .child(body)
        .child(footer)
}

/// The old `DialogFooter`: `flex flex-col-reverse gap-2 sm:flex-row
/// sm:justify-end` — at desktop width the row form wins.
pub(crate) fn footer_row(theme: &Theme, buttons: Vec<impl gpui::IntoElement>) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(theme.spacing.sp_2)
        .children(buttons)
}

/// A body paragraph: the dialog's default size, normal weight (the old
/// `<p className="font-normal">`).
pub(crate) fn paragraph(theme: &Theme, rich: StyledText) -> Div {
    div().text_size(theme.typography.base).child(rich)
}

/// Wraps a dialog name input's built div in a [`FocusedFieldElement`], so
/// the host view's `EntityInputHandler` registers against the dialog's
/// field handle during paint — without the registration the keystrokes
/// never reach the field (the search field's wrapper does the same for
/// the search handle).
pub(crate) fn focused_name_field(
    input: Input,
    theme: &Theme,
    dialog_field: Option<&FocusHandle>,
    cx: &mut Context<ProjectsView>,
) -> AnyElement {
    match dialog_field {
        Some(handle) => FocusedFieldElement::new(
            handle.clone(),
            cx.entity().clone(),
            input.focus_handle(handle).build(theme),
        )
        .into_any_element(),
        None => input.build(theme).into_any_element(),
    }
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

/// The localized rich text as an element-ready [`StyledText`] — the old
/// `tc()` with its `<b>` / `<br>` / `<path>` components.
pub(crate) fn rich(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &str,
    values: &Values,
) -> StyledText {
    let (text, runs) = rich_parts(theme, locales, language, key, values);
    StyledText::new(text).with_runs(runs)
}

/// A non-spinning icon at `size` (the old `w-5 h-5` warning icon).
fn svg_icon(icon: Icon, color: Rgba, size: Pixels) -> Div {
    div().w(size).h(size).child(
        svg()
            .data(&svg_bytes(icon, color))
            // gpui paints an svg only when its own style carries a
            // text color; the old icon inherits it from its parent.
            .text_color(color)
            .w_full()
            .h_full(),
    )
}

/// A standalone `animate-spin` icon: one turn per second (the old
/// `w-5 h-5 animate-spin` spinner).
pub(crate) fn spinner(icon: Icon, color: Rgba, size: Pixels, id: &'static str) -> Stateful<Div> {
    div().id(ElementId::Name(id.into())).w(size).h(size).child(
        svg()
            .data(&svg_bytes(icon, color))
            .text_color(color)
            .w_full()
            .h_full()
            .with_timed_transformation(TimedTransformation::rotation(
                Duration::from_secs(1),
                Transformation::default(),
            )),
    )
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

    /// The remove dialog's directory button: disabled while the project
    /// directory is gone or a removal is pending; the label switches to the
    /// retry text once a directory-removal error is shown —
    /// `RemoveProjectDialog.tsx`.
    #[test]
    fn remove_directory_button_rules() {
        assert!(!remove_dir_button_disabled(true, false));
        assert!(remove_dir_button_disabled(false, false));
        assert!(remove_dir_button_disabled(true, true));

        assert_eq!(
            remove_dir_button_label(false, false),
            "projects:button:remove directory"
        );
        assert_eq!(
            remove_dir_button_label(true, false),
            "projects:button:retry remove directory",
            "the retry label shows once a directory-removal error is displayed"
        );
        assert_eq!(
            remove_dir_button_label(true, true),
            "projects:button:remove directory",
            "a retry in flight shows the base label"
        );
    }

    /// The copy dialog's Create button: disabled while the name check is
    /// running or the name is bad (already exists / invalid folder name);
    /// warnings still allow creating — `-copy-project.tsx`'s
    /// `canCreateProject`.
    #[test]
    fn copy_create_button_rules() {
        assert!(
            !copy_create_enabled(&CopyNameCheck::Checking),
            "creating while the check is pending is disabled"
        );
        assert!(copy_create_enabled(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::Ok
        )));
        assert!(copy_create_enabled(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::MayCompatibilityProblem
        )));
        assert!(copy_create_enabled(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::WideChar
        )));
        assert!(!copy_create_enabled(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::AlreadyExists
        )));
        assert!(!copy_create_enabled(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::InvalidNameForFolderName
        )));
    }

    /// The copy dialog's name-check hint: the checking state renders the
    /// spinner (no text); every result renders its localized hint in the
    /// old UI's semantic color — `ProjectNameCheckResult`.
    #[test]
    fn copy_name_check_hint_mapping() {
        assert!(copy_name_hint(&CopyNameCheck::Checking).is_none());

        let ok = copy_name_hint(&CopyNameCheck::Done(TauriProjectDirCheckResult::Ok)).unwrap();
        assert_eq!(ok.0, CopyHintColor::Success);
        assert_eq!(ok.1, "projects:hint:create project ready");

        let invalid = copy_name_hint(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::InvalidNameForFolderName,
        ))
        .unwrap();
        assert_eq!(invalid.0, CopyHintColor::Destructive);
        assert_eq!(invalid.1, "projects:hint:invalid project name");

        let symbol = copy_name_hint(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::MayCompatibilityProblem,
        ))
        .unwrap();
        assert_eq!(symbol.0, CopyHintColor::Warning);
        assert_eq!(symbol.1, "projects:hint:warn symbol in project name");

        let wide =
            copy_name_hint(&CopyNameCheck::Done(TauriProjectDirCheckResult::WideChar)).unwrap();
        assert_eq!(wide.0, CopyHintColor::Warning);
        assert_eq!(wide.1, "projects:hint:warn multibyte char in project name");

        let exists = copy_name_hint(&CopyNameCheck::Done(
            TauriProjectDirCheckResult::AlreadyExists,
        ))
        .unwrap();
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
