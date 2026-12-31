/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Settings and setup share the same data, optimistic writes and picker results.

pub const BACKUP_FORMATS: [&str; 4] = ["default", "zip-store", "zip-fast", "zip-best"];

use std::collections::VecDeque;
use std::path::PathBuf;

use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::error::RustError;
use alcom_core::operations::settings::{TauriEnvironmentSettings, TauriSyncWithLitedbMode};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, TrackedOperation, spawn_task_with_wake};
use crate::i18n::Values;
use crate::widgets::toast::ToastKind;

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

/// One effect a gui-config screen asks [`crate::projects_view::ProjectsView`]
/// to apply: the old mutations' invalidations and global side effects.
pub enum SettingsSurfaceEffect {
    /// Raise a toast: the locale key and its interpolation values, the old
    /// `toastSuccess(tc(key))`.
    Toast {
        /// The toast kind.
        kind: ToastKind,
        /// The locale key.
        key: &'static str,
        /// The key's interpolation values.
        values: Values,
    },
    /// Surface a thrown core error (the old `toastThrownError`).
    Thrown(RustError),
    /// Re-run the settings query (the old `invalidateQueries`).
    Reload,
    /// Apply the UI language immediately (the old `i18next.changeLanguage`)
    /// and persist it; the root view owns the language state.
    Language(String),
    /// Apply the UI theme immediately (the old
    /// `document.documentElement.setAttribute("class", …)`) and persist it.
    Theme(String),
    /// Apply the compact density immediately (the old root
    /// `data-compact` attribute, set on success by the "Compact GUI
    /// Elements" switch) and persist it.
    Compact(bool),
    /// Navigate to the licenses child route (the old
    /// `<Link to={"/settings/licenses"}>`).
    Licenses,
    /// Close the wizard (the finish page's Next: the old
    /// `navigate({ to: "/projects" })`); the setup wizard raises it from
    /// its finish view, the settings screen never does.
    Close,
    /// Open the native file/folder picker the path rows and the add-unity
    /// button use (the old `environmentPick*` commands' tauri dialogs); the
    /// root view passes the result to the shared form's picker handler.
    Pick(PickKind),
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

/// The sync-mode warnings the old `ProjectSyncModeWarning` shows.
pub fn sync_mode_warning_keys(mode: TauriSyncWithLitedbMode) -> Vec<&'static str> {
    match mode {
        TauriSyncWithLitedbMode::ProjectsUnion => {
            vec!["settings:projects:sync-mode:warning:ProjectsUnion"]
        }
        TauriSyncWithLitedbMode::TrustLitedb => {
            vec!["settings:projects:sync-mode:warning:TrustLitedb"]
        }
        TauriSyncWithLitedbMode::AskForUser => Vec::new(),
    }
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
pub enum PreviousSetting {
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

pub struct PendingWrite {
    pub previous: PreviousSetting,
    pub rx: UnboundedReceiver<TaskEvent<(), ()>>,
}

/// The shared gui-config screen machine (ticket #038 Card 3): the state
/// accessors are required (the screens' fields stay private to their
/// modules); everything else is a default on top of them.
pub trait SettingsSurface {
    // Required: the one-line state accessors.

    /// The app environment the operations run against.
    fn env(&self) -> &AppEnv;
    /// The global info the screen reads.
    fn global(&self) -> &SettingsGlobal;
    /// The mirrored gui-config language.
    fn language(&self) -> &str;
    /// The mirrored gui-config theme.
    fn theme(&self) -> &str;
    /// The language mirror, mutably.
    fn language_mut(&mut self) -> &mut String;
    /// The theme mirror, mutably.
    fn theme_mut(&mut self) -> &mut String;
    /// The settings query's load state, mutably.
    fn load_mut(&mut self) -> &mut SettingsLoad;
    /// The load's tracked operation, mutably.
    fn load_op_mut(&mut self) -> &mut Option<TrackedOperation>;
    /// The load's completion queue, mutably.
    fn load_rx_mut(&mut self) -> &mut Option<UnboundedReceiver<TaskEvent<(), SettingsData>>>;
    /// The effect pool, mutably.
    fn effects_mut(&mut self) -> &mut Vec<SettingsSurfaceEffect>;
    /// The in-flight write pool, mutably.
    fn writes_mut(&mut self) -> &mut VecDeque<PendingWrite>;
    /// Called after a worker enqueues its final result.
    fn wake_after_task(&self) -> impl FnOnce() + Send + 'static {
        || {}
    }

    // Defaults: the shared machine.

    /// Runs the settings query (the old `environmentGetSettings`).
    fn load(&mut self) {
        *self.load_mut() = SettingsLoad::Loading;
        self.start_load();
    }

    fn start_load(&mut self) {
        let env = self.env().clone();
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let future = async move {
            alcom_core::operations::settings::get_settings(&env.settings, &env.config, &env.io)
                .await
        };
        let task = spawn_task_with_wake(&env.tokio, &tx, &cancel, future, self.wake_after_task());
        *self.load_op_mut() = Some(task);
        *self.load_rx_mut() = Some(rx);
    }

    /// Drains the load's completion queue into the load state, throwing on
    /// failure (the old mutation's `onError`).
    fn drain_load(&mut self, effects: &mut Vec<SettingsSurfaceEffect>) {
        if let Some(mut rx) = self.load_rx_mut().take() {
            let mut finished = false;
            while let Ok(event) = rx.try_recv() {
                match event {
                    TaskEvent::Finished(Ok(data)) => {
                        *self.load_mut() = SettingsLoad::Loaded(Box::new(data));
                        finished = true;
                    }
                    TaskEvent::Finished(Err(err)) => {
                        *self.load_mut() = SettingsLoad::Failed(crate::thrown_error::message(&err));
                        finished = true;
                        effects.push(SettingsSurfaceEffect::Thrown(err));
                    }
                    _ => {}
                }
            }
            if !finished {
                *self.load_rx_mut() = Some(rx);
            }
        }
    }

    /// Queue the save after earlier edits to this form.
    fn write_field(
        &mut self,
        previous: PreviousSetting,
        future: impl Future<Output = Result<(), RustError>> + Send + 'static,
    );

    /// The language selector's change: apply immediately, persist, and roll
    /// back with a thrown toast on failure (the old mutation).
    fn set_language(&mut self, code: String) {
        if code == *self.language() {
            return;
        }
        let previous = std::mem::replace(self.language_mut(), code.clone());
        self.effects_mut()
            .push(SettingsSurfaceEffect::Language(code.clone()));
        let config = self.env().config.clone();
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
    fn set_theme(&mut self, mode: String) {
        if mode == *self.theme() {
            return;
        }
        let previous = std::mem::replace(self.theme_mut(), mode.clone());
        self.effects_mut()
            .push(SettingsSurfaceEffect::Theme(mode.clone()));
        let config = self.env().config.clone();
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.theme = mode;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::Theme(previous), future);
    }

    /// The native workspace reads this flag when animating switches.
    fn set_gui_animation(&mut self, value: bool) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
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

    /// The compact-mode checkbox: optimistic field update + persist. The
    /// effect also flips the view's density theme (the old UI sets the root
    /// `data-compact` attribute on success — settings
    /// `common-setting-parts.tsx:222-227`; GPUI applies optimistically like
    /// the Language/Theme effects and restores on write failure).
    fn set_gui_compact(&mut self, value: bool) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
            return;
        };
        let previous = data.gui_compact;
        data.gui_compact = value;
        self.effects_mut()
            .push(SettingsSurfaceEffect::Compact(value));
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.gui_compact = value;
            guard.save().await?;
            Ok(())
        };
        self.write_field(PreviousSetting::GuiCompact(previous), future);
    }

    /// The VCC-protocol checkbox.
    fn set_use_alcom_for_vcc_protocol(&mut self, value: bool) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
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
    fn set_backup_format(&mut self, format: String) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
            return;
        };
        let previous = data.backup_format.clone();
        data.backup_format = format.clone();
        let future = async move {
            alcom_core::operations::settings::set_backup_format(&config, format).await
        };
        self.write_field(PreviousSetting::BackupFormat(previous), future);
    }

    /// Drains the write pool: a failure rolls the optimistic value back
    /// (the old mutation's `onError`) and throws.
    fn drain_writes(&mut self, effects: &mut Vec<SettingsSurfaceEffect>) {
        // Writes are serialized. An earlier failure carries its rollback
        // value forward when a newer edit to the same field is pending.
        use tokio::sync::mpsc::error::TryRecvError;
        while let Some(first) = self.writes_mut().front_mut() {
            let result = match first.rx.try_recv() {
                Ok(TaskEvent::Finished(result)) => result,
                Ok(_) => continue,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => Err(RustError::unrecoverable_str(
                    "The settings writer stopped before saving",
                )),
            };
            let previous = self.writes_mut().pop_front().unwrap().previous;
            if let Err(err) = result {
                if let Some(next) = self.writes_mut().iter_mut().find(|next| {
                    std::mem::discriminant(&next.previous) == std::mem::discriminant(&previous)
                }) {
                    next.previous = previous;
                } else {
                    self.rollback_write(previous, effects);
                }
                effects.push(SettingsSurfaceEffect::Thrown(err));
            }
        }
    }

    fn rollback_write(
        &mut self,
        previous: PreviousSetting,
        effects: &mut Vec<SettingsSurfaceEffect>,
    ) {
        use PreviousSetting::*;
        match previous {
            Language(code) => {
                *self.language_mut() = code.clone();
                effects.push(SettingsSurfaceEffect::Language(code));
            }
            Theme(mode) => {
                *self.theme_mut() = mode.clone();
                effects.push(SettingsSurfaceEffect::Theme(mode));
            }
            setting => {
                if let GuiCompact(value) = setting {
                    effects.push(SettingsSurfaceEffect::Compact(value));
                }
                let Some(data) = self.load_mut().data_mut() else {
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

    /// Raises the picker effect for `kind`.
    fn pick(&mut self, kind: PickKind) {
        self.effects_mut().push(SettingsSurfaceEffect::Pick(kind));
    }
}
