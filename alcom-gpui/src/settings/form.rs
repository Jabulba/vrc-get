/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Settings and setup share the same data, optimistic writes and picker results.

use super::SettingsScreen;
use std::path::PathBuf;

use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::error::RustError;
use alcom_core::operations::settings::{TauriEnvironmentSettings, TauriSyncWithLitedbMode};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::background::{CancelToken, TaskEvent, spawn_task_with_wake, task_result};
use crate::i18n::Values;
use crate::widgets::toast::ToastKind;

pub const BACKUP_FORMATS: [&str; 4] = ["default", "zip-store", "zip-fast", "zip-best"];

/// The environment settings surface the screen shows: the old
/// `environmentGetSettings` query's payload.
pub type SettingsData = TauriEnvironmentSettings;

/// The load state of the settings query (the old `useSuspenseQuery`).
#[derive(Debug)]
pub enum SettingsLoad {
    /// Nothing loaded yet.
    NotLoaded,
    /// A load is in flight (the old suspense fallback).
    Loading,
    /// Loaded successfully.
    Loaded(Box<SettingsData>),
    /// The last load failed.
    Failed(String),
}

impl SettingsLoad {
    /// Whether the query is still loading.
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::NotLoaded | Self::Loading)
    }

    /// The loaded data, when there is any.
    pub fn data(&self) -> Option<&SettingsData> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }

    /// The loaded data, mutably.
    pub fn data_mut(&mut self) -> Option<&mut SettingsData> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }
}

/// Settings and Setup ask the window to apply these changes.
pub enum SettingsEffect {
    Toast {
        /// The toast kind.
        kind: ToastKind,
        /// The locale key.
        key: &'static str,
        /// The key's interpolation values.
        values: Values,
    },
    Thrown(RustError),
    Reload,
    Language(String),
    Theme(String),
    Compact(bool),
    /// Return to Projects after saving the last Setup step.
    Close,
}

/// The picker the path rows and the add-unity button open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    /// The Unity Hub executable (the old `environmentPickUnityHub`).
    UnityHub,
    /// The default project folder (the old `environmentPickProjectDefaultPath`).
    ProjectDefaultPath,
    /// The backup folder (the old `environmentPickProjectBackupPath`).
    ProjectBackupPath,
    /// A Unity editor executable (the old `environmentPickUnity`).
    Unity,
}

/// Validates a picked path the way the old pick commands do: the non-UTF-8
/// round trip and, for the Unity Hub/Unity picks, the macOS app-bundle
/// check. `None` is the caller's cue to raise the invalid-pick toast.
pub fn validate_pick(kind: PickKind, path: PathBuf) -> Option<String> {
    let path = path.into_os_string().into_string().ok()?;
    match kind {
        PickKind::UnityHub => validate_app_bundle(&path, "Contents/MacOS/Unity Hub"),
        PickKind::Unity => validate_app_bundle(&path, "Contents/MacOS/Unity"),
        _ => Some(path),
    }
}

/// The macOS `.app` validation the old pick commands apply: a picked bundle
/// resolves to the executable inside it, and a bundle without one is an
/// invalid selection. Other platforms accept any path.
pub(crate) fn validate_app_bundle(path: &str, inner: &str) -> Option<String> {
    if cfg!(target_os = "macos") {
        let picked = std::path::Path::new(path);
        if picked
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            let mut resolved = picked.to_path_buf();
            resolved.push(inner);
            if !resolved.exists() {
                return None;
            }
            return Some(resolved.to_string_lossy().into_owned());
        }
    }
    Some(path.to_string())
}

/// The project-path warnings the old `ProjectPathWarnings` shows, as locale
/// keys. `app_data` is the old `globalInfo.appData` (empty outside Windows).
pub fn project_path_warning_keys(
    path: &str,
    is_windows: bool,
    app_data: &str,
) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if path.contains(' ') {
        keys.push("settings:warning:whitespace");
    }
    if is_windows && path.chars().any(|ch| !('\u{20}'..='\u{7F}').contains(&ch)) {
        keys.push("settings:warning:non-ascii");
    }
    if is_windows && !app_data.is_empty() && path.starts_with(app_data) {
        keys.push("settings:warning:in-app-data");
    }
    keys
}

/// The backup-path warnings the old `BackupPathWarnings` shows.
pub fn backup_path_warning_keys(
    backup_path: &str,
    is_windows: bool,
    app_data: &str,
) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if is_windows && !app_data.is_empty() && backup_path.starts_with(app_data) {
        keys.push("settings:warning:in-app-data");
    }
    keys
}

/// The global info fields the settings screen consumes (the old
/// `globalThis.vrcGetGlobalInfo` surface).
#[derive(Clone)]
pub struct SettingsGlobal {
    /// `globalInfo.defaultUnityArguments`.
    pub default_unity_arguments: Vec<String>,
    /// `globalInfo.osType` — the old `"Linux"` gates the libxml2 section.
    pub os_type: String,
    /// `globalInfo.osInfo` — the human-readable OS description.
    pub os_info: String,
    /// `globalInfo.arch`.
    pub arch: String,
    /// `globalInfo.webviewVersion` — GPUI embeds no webview, and the old
    /// command's non-tauri fallback is `"unknown"`.
    pub webview_version: String,
    /// `globalInfo.version`.
    pub version: String,
    /// `globalInfo.commitHash`.
    pub commit_hash: Option<String>,
    /// `globalInfo.appData` (empty outside Windows).
    pub app_data: String,
    /// `globalInfo.vpmHomeFolder` — the files-and-directories card.
    pub vpm_home_folder: String,
    /// `globalInfo.checkForUpdates` gates the update buttons and the beta
    /// checkbox.
    pub check_for_updates: bool,
    /// `globalInfo.shouldInstallDeepLink` gates the deep-link section.
    pub should_install_deep_link: bool,
    /// `globalInfo.registersAlcomScheme` picks the deep-link copy variant.
    pub registers_alcom_scheme: bool,
}

/// Builds the global info the way the shipping GUI builds it
/// (`vrc-get-gui/src/commands/uri_custom_scheme.rs::global_info_json`).
pub fn global_info(vpm_home_folder: &str) -> SettingsGlobal {
    let is_appimage = crate::cutover::is_appimage();
    SettingsGlobal {
        default_unity_arguments: Vec::new(),
        os_type: os_type_name().to_string(),
        os_info: alcom_core::os::os_info().to_string(),
        arch: std::env::consts::ARCH.to_string(),
        webview_version: "unknown".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit_hash: option_env!("COMMIT_HASH").map(str::to_string),
        app_data: app_data_dir(),
        vpm_home_folder: vpm_home_folder.to_string(),
        check_for_updates: crate::updater::UpdaterService::has_built_in_feeds()
            && (cfg!(any(target_os = "macos", target_os = "windows")) || is_appimage),
        should_install_deep_link: crate::cutover::registration_supported(
            crate::cutover::REGISTRATION_POLICY,
            is_appimage,
        ),
        registers_alcom_scheme: alcom_core::protocol::registers_alcom_scheme(is_appimage),
    }
}

/// The old `cfg_select!` OS type name.
pub fn os_type_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Darwin"
    } else if cfg!(target_os = "windows") {
        "WindowsNT"
    } else {
        "Linux"
    }
}

/// The old `globalInfo.appData`: the Windows app-data directory, empty
/// elsewhere.
pub fn app_data_dir() -> String {
    #[cfg(target_os = "windows")]
    {
        alcom_core::os::app_data().to_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        String::new()
    }
}

/// The rollback value identifies its own setting and retains the type
/// used by the form. No config serialization is needed to undo a write.
#[derive(Debug, Clone)]
pub(super) enum PreviousSetting {
    Language(String),
    Theme(String),
    GuiAnimation(bool),
    GuiCompact(bool),
    ReleaseChannel(String),
    UseAlcomForVccProtocol(bool),
    ShowPrereleasePackages(bool),
    UseOfficialRepository(bool),
    UseCuratedRepository(bool),
    BackupFormat(String),
    ExcludeVpmPackagesFromBackup(bool),
    ProjectListSyncMode(TauriSyncWithLitedbMode),
    UnityHubAccessMethod(UnityHubAccessMethod),
    Libxml2MissingAction(Libxml2MissingAction),
}

pub(super) struct PendingWrite {
    pub previous: PreviousSetting,
    pub rx: UnboundedReceiver<TaskEvent<(), ()>>,
}

impl SettingsScreen {
    pub(crate) fn load(&mut self) {
        // Keep the current page and scroll position during a refresh.
        if self.load.data().is_none() {
            self.load = SettingsLoad::Loading;
        }
        let env = self.env.clone();
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let future = async move {
            alcom_core::operations::settings::get_settings(&env.settings, &env.config, &env.io)
                .await
        };
        let task = spawn_task_with_wake(&env.tokio, &tx, &cancel, future, self.wake_after_task());
        self.load_op = Some(task);
        self.load_rx = Some(rx);
    }

    pub(super) fn drain_load(&mut self, effects: &mut Vec<SettingsEffect>) {
        let Some(rx) = &mut self.load_rx else {
            return;
        };
        let Some(result) = task_result(rx, "The settings loader stopped before finishing") else {
            return;
        };
        self.load_rx = None;
        self.load_op = None;
        self.load = match result {
            Ok(data) => SettingsLoad::Loaded(Box::new(data)),
            Err(err) => {
                let message = crate::thrown_error::message(&err);
                effects.push(SettingsEffect::Thrown(err));
                SettingsLoad::Failed(message)
            }
        };
    }

    pub(super) fn write_field(
        &mut self,
        previous: PreviousSetting,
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
        self.writes.push_back(PendingWrite { previous, rx });
    }

    /// The language selector's change: apply immediately, persist, and roll
    /// back with a thrown toast on failure (the old mutation).
    pub(crate) fn set_language(&mut self, code: String) {
        if code == self.language {
            return;
        }
        let previous = std::mem::replace(&mut self.language, code.clone());
        self.effects.push(SettingsEffect::Language(code.clone()));
        let config = self.env.config.clone();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.language = code;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::Language(previous), future);
    }

    /// The theme selector's change: apply immediately, persist, and roll
    /// back with a thrown toast on failure (the old mutation).
    pub(crate) fn set_theme(&mut self, mode: String) {
        if mode == self.theme {
            return;
        }
        let previous = std::mem::replace(&mut self.theme, mode.clone());
        self.effects.push(SettingsEffect::Theme(mode.clone()));
        let config = self.env.config.clone();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.theme = mode;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::Theme(previous), future);
    }

    /// The native workspace reads this flag when animating switches.
    pub(crate) fn set_gui_animation(&mut self, value: bool) {
        let config = self.env.config.clone();
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.gui_animation;
        data.gui_animation = value;
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.gui_animation = value;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::GuiAnimation(previous), future);
    }

    /// Apply compact mode immediately and restore the previous density on failure.
    pub(crate) fn set_gui_compact(&mut self, value: bool) {
        let config = self.env.config.clone();
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.gui_compact;
        data.gui_compact = value;
        self.effects.push(SettingsEffect::Compact(value));
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.gui_compact = value;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::GuiCompact(previous), future);
    }

    /// The VCC-protocol checkbox.
    pub(crate) fn set_use_alcom_for_vcc_protocol(&mut self, value: bool) {
        let config = self.env.config.clone();
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.use_alcom_for_vcc_protocol;
        data.use_alcom_for_vcc_protocol = value;
        let future = async move {
            alcom_core::operations::settings::set_use_alcom_for_vcc_protocol(&config, value).await
        };
        self.write_field(PreviousSetting::UseAlcomForVccProtocol(previous), future);
    }

    /// The backup-format selector.
    pub(crate) fn set_backup_format(&mut self, format: String) {
        let config = self.env.config.clone();
        let Some(data) = self.load.data_mut() else {
            return;
        };
        let previous = data.backup_format.clone();
        data.backup_format = format.clone();
        let future = async move {
            alcom_core::operations::settings::set_backup_format(&config, format).await
        };
        self.write_field(PreviousSetting::BackupFormat(previous), future);
    }

    pub(super) fn drain_writes(&mut self, effects: &mut Vec<SettingsEffect>) {
        // Writes are serialized. An earlier failure carries its rollback
        // value forward when a newer edit to the same field is pending.
        while let Some(first) = self.writes.front_mut() {
            let Some(result) =
                task_result(&mut first.rx, "The settings writer stopped before saving")
            else {
                break;
            };
            let previous = self.writes.pop_front().unwrap().previous;
            if let Err(err) = result {
                if let Some(next) = self.writes.iter_mut().find(|next| {
                    std::mem::discriminant(&next.previous) == std::mem::discriminant(&previous)
                }) {
                    next.previous = previous;
                } else {
                    self.rollback_write(previous, effects);
                }
                effects.push(SettingsEffect::Thrown(err));
            }
        }
    }

    fn rollback_write(&mut self, previous: PreviousSetting, effects: &mut Vec<SettingsEffect>) {
        use PreviousSetting::*;
        match previous {
            Language(code) => {
                self.language = code.clone();
                effects.push(SettingsEffect::Language(code));
            }
            Theme(mode) => {
                self.theme = mode.clone();
                effects.push(SettingsEffect::Theme(mode));
            }
            setting => {
                if let GuiCompact(value) = setting {
                    effects.push(SettingsEffect::Compact(value));
                }
                let Some(data) = self.load.data_mut() else {
                    return;
                };
                match setting {
                    GuiAnimation(value) => data.gui_animation = value,
                    GuiCompact(value) => data.gui_compact = value,
                    ShowPrereleasePackages(value) => data.show_prerelease_packages = value,
                    UseOfficialRepository(value) => data.use_official_repository = value,
                    UseCuratedRepository(value) => data.use_curated_repository = value,
                    ExcludeVpmPackagesFromBackup(value) => {
                        data.exclude_vpm_packages_from_backup = value
                    }
                    UseAlcomForVccProtocol(value) => data.use_alcom_for_vcc_protocol = value,
                    ReleaseChannel(value) => data.release_channel = value,
                    BackupFormat(value) => data.backup_format = value,
                    ProjectListSyncMode(value) => data.project_list_sync_mode = value,
                    UnityHubAccessMethod(value) => data.unity_hub_access_method = value,
                    Libxml2MissingAction(value) => data.libxml2_missing_action = value,
                    Language(_) | Theme(_) => unreachable!(),
                }
            }
        }
    }
}
