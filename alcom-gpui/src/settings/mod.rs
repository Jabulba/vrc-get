/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The settings screen and the third-party licenses page (ticket #016).
//!
//! The old UI's source is `vrc-get-gui/app/_main/settings/`: `index.tsx`
//! (the eleven cards), `licenses/index.tsx` (the licenses page) and the
//! shared parts in `vrc-get-gui/components/common-setting-parts.tsx` and
//! `unity-arguments-settings.tsx`. This module is the settings screen's
//! view contract — the dialogs, the settings-specific operations and the
//! drain's settings-only arms; the shared gui-config state machine lives
//! in [`crate::settings_surface`] (ticket #038), which this screen
//! implements. The render lives in [`render`] (settings page) and
//! [`licenses`] (licenses page).
//!
//! Behaviour contracts — the selects' option lists, the warning predicates,
//! the two editor dialogs' validation — are pure functions here so the
//! contract tests pin them without a window. The persisted surface is the
//! shared config: gui-config fields through [`alcom_core::state::GuiConfigState`]
//! and settings-file fields through [`alcom_core::operations::settings`],
//! exactly the paths the old UI's Tauri commands run, so a config written by
//! one app loads identically in the other.
//!
//! Deliberate residuals (the ticket report carries them):
//! - the OS file pickers behind the path rows' Select buttons have no gpui
//!   0.3 equivalent (the old UI uses the tauri dialog plugin), so those
//!   buttons render but cannot open a native dialog yet;
//! - compact mode persists and round-trips, but its visual `compact:`
//!   overrides (57 sites across the old UI's widgets) are not ported to the
//!   token system yet.

pub mod licenses;
pub mod render;

use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::error::RustError;
use alcom_core::operations::settings::TauriSyncWithLitedbMode;
use gpui::FocusHandle;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, TrackedOperation, spawn_task_with_wake};
use crate::i18n::Values;
use crate::settings_surface::{
    CheckboxField, OpenSelect, PendingWrite, PickKind, SettingsData, SettingsGlobal, SettingsLoad,
    SettingsSurface, SettingsSurfaceEffect, WriteKind, validate_pick,
};
use crate::widgets::toast::ToastKind;

/// The settings screen's dialogs: the launch-arguments and the
/// environment-variables editors (the old `openSingleDialog` bodies).
pub enum SettingsDialog {
    /// `LaunchArgumentsEditDialogBody`.
    LaunchArguments(LaunchArgumentsDialog),
    /// `EnvironmentVariablesEditDialogBody`.
    EnvironmentVariables(EnvironmentVariablesDialog),
}

/// The launch-arguments editor's state: the old
/// `useUnityArgumentsSettings` context.
pub struct LaunchArgumentsDialog {
    /// `customizeCommandline`: whether the list is editable (the old
    /// customize/default toggle).
    pub customize: bool,
    /// The editable list's values.
    pub args: Vec<String>,
    /// `globalInfo.defaultUnityArguments` — the reset target and the default
    /// view's list.
    pub default_args: Vec<String>,
}

impl LaunchArgumentsDialog {
    /// The list the dialog shows: the editable one while customizing, the
    /// compiled defaults otherwise (the old two branches).
    pub fn displayed(&self) -> &[String] {
        if self.customize {
            &self.args
        } else {
            &self.default_args
        }
    }

    /// The value save would write: `null` while using the defaults, the list
    /// while customizing (the old `currentValue`).
    pub fn current_value(&self) -> Option<Vec<String>> {
        self.customize.then(|| self.args.clone())
    }

    /// The validation error key gating Save, or `None` (the old
    /// `hasError`).
    pub fn error_key(&self) -> Option<&'static str> {
        (self.customize
            && self
                .args
                .iter()
                .any(|arg| arg.trim().is_empty() || arg.contains('\0')))
        .then_some("projects:hint:some arguments are empty")
    }

    /// Inserts an empty argument after the row — the old
    /// `context.add(defaultValue, { after: id })` with `defaultValue: ""`.
    pub fn add_after(&mut self, index: usize) {
        let insert_at = (index + 1).min(self.args.len());
        self.args.insert(insert_at, String::new());
    }

    /// Removes the row — the old `context.remove(id)`.
    pub fn remove(&mut self, index: usize) {
        if index < self.args.len() {
            self.args.remove(index);
        }
    }

    /// Swaps the row with the one above — the old `swap(i, i - 1)`; the
    /// first row's button renders disabled (the old `i === 0` guard).
    pub fn move_up(&mut self, index: usize) {
        if index > 0 && index < self.args.len() {
            self.args.swap(index, index - 1);
        }
    }

    /// Swaps the row with the one below — the old `swap(i, i + 1)`; the
    /// last row's button renders disabled (the old length guard).
    pub fn move_down(&mut self, index: usize) {
        if index + 1 < self.args.len() {
            self.args.swap(index, index + 1);
        }
    }
}

/// The environment-variables editor's state.
pub struct EnvironmentVariablesDialog {
    /// The reorderable name/value rows.
    pub entries: Vec<(String, String)>,
    /// Whether names are case-insensitive (the old Windows rule).
    pub case_insensitive_names: bool,
}

impl EnvironmentVariablesDialog {
    /// The first validation error key, or `None` when the list is valid —
    /// the old `errorMessage` cascade, in its order.
    pub fn error_key(&self) -> Option<&'static str> {
        if self.entries.iter().any(|(name, _)| name.trim().is_empty()) {
            return Some("settings:hint:some environment variable names are empty");
        }
        if self
            .entries
            .iter()
            .any(|(name, _)| name.contains(['=', '\0']))
        {
            return Some("settings:hint:environment variable name contains invalid char");
        }
        let mut seen: Vec<String> = Vec::with_capacity(self.entries.len());
        for (name, _) in &self.entries {
            let key = if self.case_insensitive_names {
                name.to_uppercase()
            } else {
                name.clone()
            };
            if seen.contains(&key) {
                return Some("settings:hint:duplicated environment variable names");
            }
            seen.push(key);
        }
        if self.entries.iter().any(|(_, value)| value.contains('\0')) {
            return Some("settings:hint:environment variable value contains invalid char");
        }
        None
    }

    /// The map save would write (the old `Object.fromEntries`).
    pub fn current_value(&self) -> Vec<(String, String)> {
        self.entries.clone()
    }

    /// Inserts an empty name/value pair after the row — the old
    /// `context.add(defaultValue, { after: id })` with
    /// `emptyEnvironmentVariable` (`{ name: "", value: "" }`).
    pub fn add_after(&mut self, index: usize) {
        let insert_at = (index + 1).min(self.entries.len());
        self.entries
            .insert(insert_at, (String::new(), String::new()));
    }

    /// Removes the row — the old `context.remove(id)`.
    pub fn remove(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }

    /// Swaps the row with the one above — the old `swap(i, i - 1)`; the
    /// first row's button renders disabled (the old `i === 0` guard).
    pub fn move_up(&mut self, index: usize) {
        if index > 0 && index < self.entries.len() {
            self.entries.swap(index, index - 1);
        }
    }

    /// Swaps the row with the one below — the old `swap(i, i + 1)`; the
    /// last row's button renders disabled (the old length guard).
    pub fn move_down(&mut self, index: usize) {
        if index + 1 < self.entries.len() {
            self.entries.swap(index, index + 1);
        }
    }
}

/// The Unity Hub access methods in the old select's order.
pub const HUB_ACCESS_METHODS: [UnityHubAccessMethod; 3] = [
    UnityHubAccessMethod::ReadConfig,
    UnityHubAccessMethod::CallHub,
    UnityHubAccessMethod::CallCli,
];

/// The libxml2 missing actions in the old select's order; `UseBundled`
/// appears only when a bundled libxml2 is available or already chosen.
pub fn libxml2_action_options(
    current: Libxml2MissingAction,
    bundled_available: bool,
) -> Vec<Libxml2MissingAction> {
    let mut options = vec![Libxml2MissingAction::Ask];
    if bundled_available || current == Libxml2MissingAction::UseBundled {
        options.push(Libxml2MissingAction::UseBundled);
    }
    options.push(Libxml2MissingAction::Ignore);
    options
}

/// The launch arguments the card displays: the configured list, falling back
/// to the compiled defaults (the old `unityArgs ?? defaultUnityArgs`).
pub fn displayed_unity_arguments<'a>(
    configured: Option<&'a [String]>,
    defaults: &'a [String],
) -> &'a [String] {
    configured.unwrap_or(defaults)
}

/// The fire-and-forget operations and the toast they raise on success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiscOp {
    /// `environmentClearPackageCache` → the cleared toast.
    ClearPackageCache,
    /// `deepLinkInstallVcc` → the scheme-installed toast.
    InstallVccProtocol,
    /// `utilOpen` — the open-location buttons; no success toast.
    OpenLocation,
    /// `environmentPickUnityHub` → the path-updated toast.
    PickUnityHub(PickOutcome),
    /// `environmentPickProjectDefaultPath` → the path-updated toast.
    PickProjectDefaultPath,
    /// `environmentPickProjectBackupPath` → the path-updated toast.
    PickProjectBackupPath,
    /// `environmentPickUnity` → the added/not-unity/already-added toast.
    AddUnity(PickOutcome),
}

/// The picker's outcome after the old commands' validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickOutcome {
    Success,
    Invalid,
    AlreadyAdded,
}

/// Keep editor actions disabled through both discovery and the subsequent
/// settings read. Other settings stay interactive throughout.
enum HubSync {
    Idle,
    Discovering(UnboundedReceiver<TaskEvent<(), ()>>),
    Refreshing,
}

/// The settings screen's state: the loaded surface, the mirrored gui-config
/// values, the in-flight operations and the open dialogs.
pub struct SettingsScreen {
    /// The app environment the operations run against.
    env: AppEnv,
    /// The settings query's load state.
    pub(crate) load: SettingsLoad,
    pub(crate) changed: std::sync::Arc<tokio::sync::Notify>,
    last_write: Option<tokio::task::JoinHandle<()>>,
    /// The load's tracked operation and completion queue.
    load_op: Option<TrackedOperation>,
    load_rx: Option<UnboundedReceiver<TaskEvent<(), SettingsData>>>,
    /// `config.language` — the language selector's value.
    language: String,
    /// `config.theme` — the theme selector's value.
    theme: String,
    /// The global info the screen reads.
    global: SettingsGlobal,
    hub_sync: HubSync,
    /// The select whose menu is open.
    open_select: Option<OpenSelect>,
    /// Focus handles for the open select's trigger and options.
    select_trigger_fh: Option<FocusHandle>,
    select_item_fhs: Vec<FocusHandle>,
    /// Focus handles for the settings checkboxes, indexed by
    /// [`CheckboxField`]; keyboard activation needs them.
    pub checkbox_fhs: Vec<FocusHandle>,
    /// The open dialog.
    pub dialog: Option<SettingsDialog>,
    /// The licenses child route is open (the old `/settings/licenses`).
    pub licenses_open: bool,
    /// Focus handles for the open dialog's editable fields, in field order.
    pub dialog_field_fhs: Vec<FocusHandle>,
    /// Effects collected from the operation channels, drained per frame.
    effects: Vec<SettingsSurfaceEffect>,
    /// In-flight field writes awaiting their outcome.
    writes: Vec<PendingWrite>,
    /// In-flight fire-and-forget operations and their completion queue.
    ops: Vec<TrackedOperation>,
    misc_rx: Vec<UnboundedReceiver<TaskEvent<(), (MiscOp,)>>>,
    /// The dialog-save completion queue: close on success, stay open with a
    /// thrown toast on failure (the old `dialog.close(true)` /
    /// `dialog.error`).
    dialog_save_rx: Option<UnboundedReceiver<TaskEvent<(), ()>>>,
}

impl SettingsScreen {
    /// A screen with nothing loaded; [`SettingsScreen::load`] fills it.
    pub fn new(env: AppEnv, global: SettingsGlobal) -> Self {
        let (language, theme) = {
            let config = env.config.get();
            (config.language.clone(), config.theme.clone())
        };
        Self {
            env,
            load: SettingsLoad::NotLoaded,
            changed: Default::default(),
            last_write: None,
            load_op: None,
            load_rx: None,
            language,
            theme,
            global,
            hub_sync: HubSync::Idle,
            open_select: None,
            select_trigger_fh: None,
            select_item_fhs: Vec::new(),
            checkbox_fhs: Vec::new(),
            dialog: None,
            licenses_open: false,
            dialog_field_fhs: Vec::new(),
            effects: Vec::new(),
            writes: Vec::new(),
            ops: Vec::new(),
            misc_rx: Vec::new(),
            dialog_save_rx: None,
        }
    }

    /// Installs a seeded surface for the capture harness: the loaded
    /// settings plus the config values the fixture pins.
    #[cfg(test)]
    pub(crate) fn seed_for_capture(&mut self, data: SettingsData, language: String, theme: String) {
        self.load = SettingsLoad::Loaded(Box::new(data));
        self.language = language;
        self.theme = theme;
    }

    /// Whether the old `osType === "Linux"` gates a section.
    pub fn is_linux(&self) -> bool {
        self.global.os_type == "Linux"
    }

    /// The failed load's message, for the error card.
    pub fn load_error(&self) -> &str {
        match &self.load {
            SettingsLoad::Failed(message) => message,
            _ => "",
        }
    }

    /// Whether the Unity Hub reload is in flight (the old
    /// `updatingUnityPaths`, which disables the card's buttons).
    pub fn updating_unity_paths(&self) -> bool {
        !matches!(self.hub_sync, HubSync::Idle)
    }

    pub(crate) fn refreshing(&self) -> bool {
        self.load_rx.is_some()
    }

    pub(crate) fn saving_changes(&self) -> bool {
        !self.writes.is_empty() || !self.misc_rx.is_empty()
    }

    pub(crate) fn saving_dialog(&self) -> bool {
        self.dialog_save_rx.is_some()
    }

    fn spawn_misc(
        &mut self,
        future: impl std::future::Future<Output = Result<(MiscOp,), RustError>> + Send + 'static,
    ) {
        let (tx, rx) = unbounded_channel();
        spawn_task_with_wake(
            &self.env.tokio,
            &tx,
            &CancelToken::new(),
            future,
            self.wake_after_task(),
        );
        self.misc_rx.push(rx);
    }

    /// The beta-updates checkbox: the release channel's two values.
    pub fn set_release_channel_beta(&mut self, beta: bool) {
        let channel = if beta { "beta" } else { "stable" }.to_string();
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.release_channel.clone();
        data.release_channel = channel.clone();
        let config = self.env.config.clone();
        let future = async move {
            alcom_core::operations::settings::set_release_channel(&config, channel).await
        };
        self.write_field(WriteKind::ReleaseChannel, previous, future);
    }

    /// The show-prerelease checkbox (the settings-file surface).
    pub fn set_show_prerelease(&mut self, value: bool) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.show_prerelease_packages.to_string();
        data.show_prerelease_packages = value;
        let io = self.env.io.clone();
        let settings = self.env.settings.clone();
        let future = async move {
            alcom_core::operations::settings::set_show_prerelease_packages(&io, &settings, value)
                .await
        };
        self.write_field(WriteKind::ShowPrereleasePackages, previous, future);
    }

    /// The official-repository checkbox (clears the package cache).
    pub fn set_use_official_repository(&mut self, value: bool) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.use_official_repository.to_string();
        data.use_official_repository = value;
        let io = self.env.io.clone();
        let settings = self.env.settings.clone();
        let packages = self.env.packages.clone();
        let future = async move {
            alcom_core::operations::settings::set_use_official_repository(
                &io, &settings, &packages, value,
            )
            .await
        };
        self.write_field(WriteKind::UseOfficialRepository, previous, future);
    }

    /// The curated-repository checkbox (clears the package cache).
    pub fn set_use_curated_repository(&mut self, value: bool) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.use_curated_repository.to_string();
        data.use_curated_repository = value;
        let io = self.env.io.clone();
        let settings = self.env.settings.clone();
        let packages = self.env.packages.clone();
        let future = async move {
            alcom_core::operations::settings::set_use_curated_repository(
                &io, &settings, &packages, value,
            )
            .await
        };
        self.write_field(WriteKind::UseCuratedRepository, previous, future);
    }

    /// The exclude-VPM-packages checkbox.
    pub fn set_exclude_vpm_packages_from_backup(&mut self, value: bool) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.exclude_vpm_packages_from_backup.to_string();
        data.exclude_vpm_packages_from_backup = value;
        let config = self.env.config.clone();
        let future = async move {
            alcom_core::operations::settings::set_exclude_vpm_packages_from_backup(&config, value)
                .await
        };
        self.write_field(WriteKind::ExcludeVpmPackagesFromBackup, previous, future);
    }

    /// The project-list sync-mode selector.
    pub fn set_project_list_sync_mode(&mut self, mode: TauriSyncWithLitedbMode) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = format!("{:?}", data.project_list_sync_mode);
        data.project_list_sync_mode = mode;
        let io = self.env.io.clone();
        let settings = self.env.settings.clone();
        let future = async move {
            alcom_core::operations::settings::set_project_list_sync_mode(&settings, &io, mode).await
        };
        self.write_field(WriteKind::ProjectListSyncMode, previous, future);
    }

    /// The Unity Hub access-method selector.
    pub fn set_unity_hub_access_method(&mut self, method: UnityHubAccessMethod) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = format!("{:?}", data.unity_hub_access_method);
        data.unity_hub_access_method = method;
        let config = self.env.config.clone();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.unity_hub_access_method = method;
            guard.save().await?;
            Ok(())
        };
        self.write_field(WriteKind::UnityHubAccessMethod, previous, future);
    }

    /// The libxml2 missing-action selector.
    pub fn set_libxml2_missing_action(&mut self, action: Libxml2MissingAction) {
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = format!("{:?}", data.libxml2_missing_action);
        data.libxml2_missing_action = action;
        let config = self.env.config.clone();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.libxml2_missing_action = action;
            guard.save().await?;
            Ok(())
        };
        self.write_field(WriteKind::Libxml2MissingAction, previous, future);
    }

    /// The clear-package-cache button (the old success toast).
    pub fn clear_package_cache(&mut self) {
        let io = self.env.io.clone();
        let packages = self.env.packages.clone();
        let future = async move {
            alcom_core::operations::packages::clear_package_cache(&packages, &io).await?;
            Ok((MiscOp::ClearPackageCache,))
        };
        self.spawn_misc(future);
    }

    /// On entry only, show the current settings while waiting for an
    /// existing scan. Like the original mount effect, a passive waiter
    /// refetches even after a failed scan and never starts discovery.
    pub(crate) fn load_on_open(&mut self) {
        // Check before starting the read so a scan that finishes between
        // the two cannot leave an older snapshot marked as current.
        if !self.env.unity_hub_update.is_idle() {
            let hub = self.env.unity_hub_update.clone();
            self.sync_editors(async move {
                hub.wait_for_unity_path_update().await;
                Ok(())
            });
        }
        self.load();
    }

    /// Explicit reloads join the shared update and report errors (ADR-0004).
    pub fn reload_unity_from_hub(&mut self) {
        let env = self.env.clone();
        self.sync_editors(async move {
            env.unity_hub_update
                .update(&env.settings, &env.config, &env.io)
                .await?;
            Ok(())
        });
    }

    fn sync_editors(&mut self, task: impl Future<Output = Result<(), RustError>> + Send + 'static) {
        if self.updating_unity_paths() {
            return;
        }
        let (tx, rx) = unbounded_channel();
        spawn_task_with_wake(
            &self.env.tokio,
            &tx,
            &CancelToken::new(),
            task,
            self.wake_after_task(),
        );
        self.hub_sync = HubSync::Discovering(rx);
    }

    /// Opens the launch-arguments editor dialog.
    pub fn open_launch_arguments_dialog(&mut self) {
        let Some(data) = self.load.data() else {
            return;
        };
        self.dialog = Some(SettingsDialog::LaunchArguments(LaunchArgumentsDialog {
            customize: data.default_unity_arguments.is_some(),
            args: data.default_unity_arguments.clone().unwrap_or_default(),
            default_args: self.global.default_unity_arguments.clone(),
        }));
    }

    /// Opens the environment-variables editor dialog.
    pub fn open_environment_variables_dialog(&mut self) {
        let entries = self
            .load
            .data()
            .map(|data| {
                data.unity_environment_variables
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.dialog = Some(SettingsDialog::EnvironmentVariables(
            EnvironmentVariablesDialog {
                entries,
                case_insensitive_names: self.global.os_type == "WindowsNT",
            },
        ));
    }

    /// Closes the open dialog without saving.
    pub fn close_dialog(&mut self) {
        self.dialog = None;
    }

    /// Saves the launch-arguments dialog: the old `Save` button — close on
    /// success, stay open with a thrown toast on failure.
    pub fn save_launch_arguments(&mut self) {
        if self.saving_dialog() {
            return;
        }
        let Some(SettingsDialog::LaunchArguments(dialog)) = &self.dialog else {
            return;
        };
        if dialog.error_key().is_some() {
            return;
        }
        let value = dialog.current_value();
        let config = self.env.config.clone();
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let future = async move {
            alcom_core::operations::settings::set_default_unity_arguments(&config, value).await
        };
        self.ops.push(spawn_task_with_wake(
            &self.env.tokio,
            &tx,
            &cancel,
            future,
            self.wake_after_task(),
        ));
        self.dialog_save_rx = Some(rx);
    }

    /// Saves the environment-variables dialog: the old `Save` button.
    pub fn save_environment_variables(&mut self) {
        if self.saving_dialog() {
            return;
        }
        let Some(SettingsDialog::EnvironmentVariables(dialog)) = &self.dialog else {
            return;
        };
        if dialog.error_key().is_some() {
            return;
        }
        let entries = dialog.current_value();
        let config = self.env.config.clone();
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard
                .unity_environment_variables
                .clone_from(&indexmap::IndexMap::from_iter(entries));
            guard.save().await?;
            Ok(())
        };
        self.ops.push(spawn_task_with_wake(
            &self.env.tokio,
            &tx,
            &cancel,
            future,
            self.wake_after_task(),
        ));
        self.dialog_save_rx = Some(rx);
    }

    /// The "Register URL Scheme Handler Now" button: the old
    /// `deepLinkInstallVcc` and its scheme-installed toast.
    pub fn register_vcc_scheme_now(&mut self) {
        let appimage = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from);
        let future = async move {
            alcom_core::protocol::install_vcc_protocol(appimage.as_deref().map(|p| p.as_os_str()))
                .await;
            Ok((MiscOp::InstallVccProtocol,))
        };
        self.spawn_misc(future);
    }

    /// The picker's result: validate the picked path the way the old
    /// commands do, run the core apply operation, and let the drain toast
    /// the outcome.
    pub fn picked(&mut self, kind: PickKind, path: std::path::PathBuf) {
        let Some(path) = validate_pick(kind, path) else {
            // The old commands report a non-UTF-8 pick and a failed bundle
            // validation as an invalid selection.
            self.picked_invalid(kind);
            return;
        };
        match kind {
            PickKind::UnityHub => {
                let settings = self.env.settings.clone();
                let io = self.env.io.clone();
                let future = async move {
                    alcom_core::operations::settings::apply_picked_unity_hub(&settings, &io, &path)
                        .await?;
                    Ok((MiscOp::PickUnityHub(PickOutcome::Success),))
                };
                self.spawn_misc(future);
            }
            PickKind::ProjectDefaultPath => {
                let settings = self.env.settings.clone();
                let io = self.env.io.clone();
                let future = async move {
                    alcom_core::operations::settings::apply_picked_project_default_path(
                        &settings, &io, &path,
                    )
                    .await?;
                    Ok((MiscOp::PickProjectDefaultPath,))
                };
                self.spawn_misc(future);
            }
            PickKind::ProjectBackupPath => {
                let settings = self.env.settings.clone();
                let io = self.env.io.clone();
                let future = async move {
                    alcom_core::operations::settings::apply_picked_project_backup_path(
                        &settings, &io, &path,
                    )
                    .await?;
                    Ok((MiscOp::PickProjectBackupPath,))
                };
                self.spawn_misc(future);
            }
            PickKind::Unity => {
                let io = self.env.io.clone();
                let installations = self.env.unity_hub_update.clone();
                let future = async move {
                    let version =
                        vrc_get_vpm::unity::call_unity_for_version(std::path::Path::new(&path))
                            .await?;
                    let outcome = alcom_core::operations::settings::add_unity_installation(
                        &io, &path, version,
                    )
                    .await?;
                    let outcome = match outcome {
                        alcom_core::operations::settings::AddUnityInstallationOutcome::Successful => {
                            installations.notify_installations_changed();
                            PickOutcome::Success
                        }
                        alcom_core::operations::settings::AddUnityInstallationOutcome::InvalidSelection => {
                            PickOutcome::Invalid
                        }
                        alcom_core::operations::settings::AddUnityInstallationOutcome::AlreadyAdded => {
                            PickOutcome::AlreadyAdded
                        }
                    };
                    Ok((MiscOp::AddUnity(outcome),))
                };
                self.spawn_misc(future);
            }
        }
    }

    /// The invalid-selection toast of the old pick mutations.
    fn picked_invalid(&mut self, kind: PickKind) {
        self.effects.push(match kind {
            PickKind::Unity => SettingsSurfaceEffect::Toast {
                kind: ToastKind::Error,
                key: "settings:toast:not unity",
                values: Values::new(),
            },
            _ => SettingsSurfaceEffect::Toast {
                kind: ToastKind::Error,
                key: "general:toast:invalid directory",
                values: Values::new(),
            },
        });
        self.effects.push(SettingsSurfaceEffect::Reload);
    }

    /// The path row's Open Location button and the files-and-directories
    /// buttons: the old `utilOpen` — open the folder, creating it first when
    /// the old call asked for that.
    pub fn open_location(&mut self, path: String, create_if_not_exists: bool) {
        let future = async move {
            let path = std::path::Path::new(&path);
            if !path.exists() {
                if create_if_not_exists {
                    alcom_core::utils::create_dir_all_with_err(path).await?;
                } else {
                    return Err(RustError::unrecoverable_str("Path does not exist"));
                }
            }
            alcom_core::os::open_that(path)?;
            Ok((MiscOp::OpenLocation,))
        };
        self.spawn_misc(future);
    }

    /// Drains the operation channels into effects (called per frame by the
    /// root view, like the manage screen's drain).
    pub fn drain(&mut self) -> Vec<SettingsSurfaceEffect> {
        let mut effects = std::mem::take(&mut self.effects);

        // A refresh can have read the config before the last edit. Keep
        // the optimistic values visible and re-read once those writes settle.
        let overlap = self.load_rx.is_some() && !self.writes.is_empty();
        self.drain_writes(&mut effects);
        if !overlap {
            self.drain_load(&mut effects);
        } else if self.writes.is_empty() {
            self.load();
        }

        match &mut self.hub_sync {
            HubSync::Discovering(rx) => {
                while let Ok(event) = rx.try_recv() {
                    if let TaskEvent::Finished(result) = event {
                        self.hub_sync = match result {
                            Ok(()) => {
                                effects.push(SettingsSurfaceEffect::Reload);
                                HubSync::Refreshing
                            }
                            Err(err) => {
                                effects.push(SettingsSurfaceEffect::Thrown(err));
                                HubSync::Idle
                            }
                        };
                        break;
                    }
                }
            }
            HubSync::Refreshing if self.load_rx.is_none() => self.hub_sync = HubSync::Idle,
            _ => {}
        }

        if let Some(mut rx) = self.dialog_save_rx.take() {
            let mut finished = false;
            while let Ok(event) = rx.try_recv() {
                match event {
                    TaskEvent::Finished(Ok(())) => {
                        self.dialog = None;
                        effects.push(SettingsSurfaceEffect::Reload);
                        finished = true;
                    }
                    TaskEvent::Finished(Err(err)) => {
                        effects.push(SettingsSurfaceEffect::Thrown(err));
                        finished = true;
                    }
                    _ => {}
                }
            }
            if !finished {
                self.dialog_save_rx = Some(rx);
            }
        }

        // The fire-and-forget operations' outcomes: their toasts, the
        // invalidations the old mutations' `onSettled` run, and thrown
        // errors.
        let mut reload_hub = false;
        let mut finished = Vec::new();
        for (index, rx) in self.misc_rx.iter_mut().enumerate() {
            let mut seen_finished = false;
            while let Ok(event) = rx.try_recv() {
                let seen_finished_here = matches!(event, TaskEvent::Finished(_));
                match event {
                    TaskEvent::Finished(Ok((op,))) => match op {
                        MiscOp::ClearPackageCache => effects.push(SettingsSurfaceEffect::Toast {
                            kind: ToastKind::Success,
                            key: "settings:toast:package cache cleared",
                            values: Values::new(),
                        }),
                        MiscOp::InstallVccProtocol | MiscOp::OpenLocation => {}
                        MiscOp::PickUnityHub(outcome) => {
                            effects.push(SettingsSurfaceEffect::Toast {
                                kind: if outcome == PickOutcome::Success {
                                    ToastKind::Success
                                } else {
                                    ToastKind::Error
                                },
                                key: if outcome == PickOutcome::Success {
                                    "settings:toast:unity hub path updated"
                                } else {
                                    "general:toast:invalid directory"
                                },
                                values: Values::new(),
                            });
                            effects.push(SettingsSurfaceEffect::Reload);
                            // The old `onSettled` also re-runs the hub update.
                            reload_hub = true;
                        }
                        MiscOp::PickProjectDefaultPath => {
                            effects.push(SettingsSurfaceEffect::Toast {
                                kind: ToastKind::Success,
                                key: "settings:toast:default project path updated",
                                values: Values::new(),
                            });
                            effects.push(SettingsSurfaceEffect::Reload);
                        }
                        MiscOp::PickProjectBackupPath => {
                            effects.push(SettingsSurfaceEffect::Toast {
                                kind: ToastKind::Success,
                                key: "settings:toast:backup path updated",
                                values: Values::new(),
                            });
                            effects.push(SettingsSurfaceEffect::Reload);
                        }
                        MiscOp::AddUnity(outcome) => {
                            let (kind, key) = match outcome {
                                PickOutcome::Success => {
                                    (ToastKind::Success, "settings:toast:unity added")
                                }
                                PickOutcome::Invalid => {
                                    (ToastKind::Error, "settings:toast:not unity")
                                }
                                PickOutcome::AlreadyAdded => {
                                    (ToastKind::Error, "settings:toast:unity already added")
                                }
                            };
                            effects.push(SettingsSurfaceEffect::Toast {
                                kind,
                                key,
                                values: Values::new(),
                            });
                            effects.push(SettingsSurfaceEffect::Reload);
                        }
                    },
                    TaskEvent::Finished(Err(err)) => {
                        effects.push(SettingsSurfaceEffect::Thrown(err))
                    }
                    _ => {}
                }
                if seen_finished_here {
                    seen_finished = true;
                }
            }
            if seen_finished {
                finished.push(index);
            }
        }
        for index in finished.into_iter().rev() {
            self.misc_rx.remove(index);
        }
        if reload_hub {
            self.reload_unity_from_hub();
        }

        effects
    }
}

impl SettingsSurface for SettingsScreen {
    fn load(&mut self) {
        // Keep the current page and scroll position during a refresh.
        if self.load.data().is_none() {
            self.load = SettingsLoad::Loading;
        }
        self.start_load();
    }

    fn wake_after_task(&self) -> impl FnOnce() + Send + 'static {
        let changed = self.changed.clone();
        move || changed.notify_one()
    }

    fn write_field(
        &mut self,
        kind: WriteKind,
        previous: String,
        future: impl std::future::Future<Output = Result<(), RustError>> + Send + 'static,
    ) {
        // Persist rapid edits in click order, even if the runtime schedules
        // the last click first.
        let prior = self.last_write.take();
        let (tx, rx) = unbounded_channel();
        self.last_write = Some(
            spawn_task_with_wake(
                &self.env.tokio,
                &tx,
                &CancelToken::new(),
                async move {
                    if let Some(prior) = prior {
                        let _ = prior.await;
                    }
                    future.await
                },
                self.wake_after_task(),
            )
            .into_join_handle(),
        );
        self.writes.push(PendingWrite { kind, previous, rx });
    }

    fn env(&self) -> &AppEnv {
        &self.env
    }

    fn global(&self) -> &SettingsGlobal {
        &self.global
    }

    fn language(&self) -> &str {
        &self.language
    }

    fn theme(&self) -> &str {
        &self.theme
    }

    fn language_mut(&mut self) -> &mut String {
        &mut self.language
    }

    fn theme_mut(&mut self) -> &mut String {
        &mut self.theme
    }

    fn load_mut(&mut self) -> &mut SettingsLoad {
        &mut self.load
    }

    fn load_op_mut(&mut self) -> &mut Option<TrackedOperation> {
        &mut self.load_op
    }

    fn load_rx_mut(&mut self) -> &mut Option<UnboundedReceiver<TaskEvent<(), SettingsData>>> {
        &mut self.load_rx
    }

    fn effects_mut(&mut self) -> &mut Vec<SettingsSurfaceEffect> {
        &mut self.effects
    }

    fn writes_mut(&mut self) -> &mut Vec<PendingWrite> {
        &mut self.writes
    }

    fn ops_mut(&mut self) -> &mut Vec<TrackedOperation> {
        &mut self.ops
    }

    fn open_select_mut(&mut self) -> &mut Option<OpenSelect> {
        &mut self.open_select
    }

    fn select_trigger_fh_mut(&mut self) -> &mut Option<FocusHandle> {
        &mut self.select_trigger_fh
    }

    fn select_item_fhs_mut(&mut self) -> &mut Vec<FocusHandle> {
        &mut self.select_item_fhs
    }

    fn checkbox_fhs_mut(&mut self) -> &mut Vec<FocusHandle> {
        &mut self.checkbox_fhs
    }

    fn set_checkbox(&mut self, field: CheckboxField, value: bool) {
        match field {
            CheckboxField::GuiAnimation => self.set_gui_animation(value),
            CheckboxField::GuiCompact => self.set_gui_compact(value),
            CheckboxField::ShowPrerelease => self.set_show_prerelease(value),
            CheckboxField::DisableOfficialRepository => self.set_use_official_repository(!value),
            CheckboxField::DisableCuratedRepository => self.set_use_curated_repository(!value),
            CheckboxField::BetaUpdates => self.set_release_channel_beta(value),
            CheckboxField::UseAlcomForVccProtocol => self.set_use_alcom_for_vcc_protocol(value),
            CheckboxField::ExcludeVpmPackagesFromBackup => {
                self.set_exclude_vpm_packages_from_backup(value)
            }
        }
    }
}

#[cfg(test)]
mod tests;
