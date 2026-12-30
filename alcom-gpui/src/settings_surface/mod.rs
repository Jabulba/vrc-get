/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The shared gui-config screen surface (ticket #038 Card 3): the state
//! machine and the render primitives both gui-config screens (the settings
//! page and the setup wizard) run on — the environment load/query, the
//! mirror setters, the pending-write pool with its rollback fold, the pick
//! validation, and the select/checkbox/row builders in [`render`].
//!
//! Setup holds the same live SettingsScreen as the Settings route so
//! pickers, refreshes and pending writes follow the form between routes.

pub mod render;

use std::path::PathBuf;

use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::error::RustError;
use alcom_core::operations::settings::{TauriEnvironmentSettings, TauriSyncWithLitedbMode};
use gpui::{App, FocusHandle};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::AppEnv;
use crate::background::{
    CancelToken, TaskEvent, TrackedOperation, spawn_task, spawn_task_with_wake,
};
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

/// Which select's menu is open (only one at a time, as in radix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSelect {
    /// The appearance card's language selector.
    Language,
    /// The appearance card's theme selector.
    Theme,
    /// The unity installations card's access-method selector.
    UnityHubAccessMethod,
    /// The unity launch card's libxml2 selector (Linux only).
    Libxml2MissingAction,
    /// The backup card's format selector.
    BackupFormat,
    /// The project management card's sync-mode selector.
    ProjectSyncMode,
}

/// The checkboxes a settings row owns, so a toggle routes to the right
/// setter (the old per-field mutations); the wizard's subset keeps the same
/// variant names and indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckboxField {
    /// `guiAnimation`.
    GuiAnimation,
    /// `guiCompact`.
    GuiCompact,
    /// `showPrereleasePackages`.
    ShowPrerelease,
    /// The inverse of `useOfficialRepository`.
    DisableOfficialRepository,
    /// The inverse of `useCuratedRepository`.
    DisableCuratedRepository,
    /// `releaseChannel == beta`.
    BetaUpdates,
    /// `useAlcomForVccProtocol`.
    UseAlcomForVccProtocol,
    /// `excludeVpmPackagesFromBackup`.
    ExcludeVpmPackagesFromBackup,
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
        check_for_updates: cfg!(any(target_os = "macos", target_os = "windows")) || is_appimage,
        should_install_deep_link: alcom_core::protocol::should_install_deep_link(is_appimage),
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

/// The field an in-flight write mutates, so a failed write can restore the
/// value it replaced (the old mutation's `onError` rollback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteKind {
    Language,
    Theme,
    GuiAnimation,
    GuiCompact,
    ReleaseChannel,
    UseAlcomForVccProtocol,
    ShowPrereleasePackages,
    UseOfficialRepository,
    UseCuratedRepository,
    BackupFormat,
    ExcludeVpmPackagesFromBackup,
    ProjectListSyncMode,
    UnityHubAccessMethod,
    Libxml2MissingAction,
}

/// One in-flight write awaiting its outcome.
pub struct PendingWrite {
    pub kind: WriteKind,
    pub previous: String,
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
    fn writes_mut(&mut self) -> &mut Vec<PendingWrite>;
    /// The fire-and-forget operation pool, mutably.
    fn ops_mut(&mut self) -> &mut Vec<TrackedOperation>;
    /// The open select's flag, mutably.
    fn open_select_mut(&mut self) -> &mut Option<OpenSelect>;
    /// The open select's trigger focus handle, mutably.
    fn select_trigger_fh_mut(&mut self) -> &mut Option<FocusHandle>;
    /// The open select's option focus handles, mutably.
    fn select_item_fhs_mut(&mut self) -> &mut Vec<FocusHandle>;
    /// The checkbox focus handles, mutably.
    fn checkbox_fhs_mut(&mut self) -> &mut Vec<FocusHandle>;
    /// Routes a checkbox toggle to its setter (the old per-field mutation).
    fn set_checkbox(&mut self, field: CheckboxField, value: bool);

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

    /// The open select's trigger focus handle, created on first use.
    fn select_trigger_handle(&mut self, cx: &mut App) -> FocusHandle {
        self.select_trigger_fh_mut()
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// The checkbox's focus handle for `field`, created on first use.
    fn checkbox_focus_handle(&mut self, field: CheckboxField, cx: &mut App) -> FocusHandle {
        let index = field as usize;
        self.checkbox_fhs_mut()
            .resize_with(index + 1, || cx.focus_handle());
        self.checkbox_fhs_mut()[index].clone()
    }

    /// Opens or closes the named select's menu (radix: one at a time).
    fn set_open_select(&mut self, select: Option<OpenSelect>) {
        *self.open_select_mut() = select;
    }

    /// Spawns a field write with the old mutation's optimistic update,
    /// rollback and thrown-error toast.
    fn write_field(
        &mut self,
        kind: WriteKind,
        previous: String,
        future: impl Future<Output = Result<(), RustError>> + Send + 'static,
    ) {
        let env = self.env().clone();
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        self.ops_mut()
            .push(spawn_task(&env.tokio, &tx, &cancel, future));
        self.writes_mut().push(PendingWrite { kind, previous, rx });
    }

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
        self.write_field(WriteKind::Language, previous, future);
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
        self.write_field(WriteKind::Theme, previous, future);
    }

    /// The native workspace reads this flag when animating switches.
    fn set_gui_animation(&mut self, value: bool) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
            return;
        };
        let previous = data.gui_animation.to_string();
        data.gui_animation = value;
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.gui_animation = value;
            guard.save().await?;
            Ok(())
        };
        self.write_field(WriteKind::GuiAnimation, previous, future);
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
        let previous = data.gui_compact.to_string();
        data.gui_compact = value;
        self.effects_mut()
            .push(SettingsSurfaceEffect::Compact(value));
        let future = async move {
            let mut guard = config.load_mut().await?;
            guard.gui_compact = value;
            guard.save().await?;
            Ok(())
        };
        self.write_field(WriteKind::GuiCompact, previous, future);
    }

    /// The VCC-protocol checkbox.
    fn set_use_alcom_for_vcc_protocol(&mut self, value: bool) {
        let config = self.env().config.clone();
        let Some(data) = self.load_mut().data_mut() else {
            return;
        };
        let previous = data.use_alcom_for_vcc_protocol.to_string();
        data.use_alcom_for_vcc_protocol = value;
        let future = async move {
            alcom_core::operations::settings::set_use_alcom_for_vcc_protocol(&config, value).await
        };
        self.write_field(WriteKind::UseAlcomForVccProtocol, previous, future);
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
        self.write_field(WriteKind::BackupFormat, previous, future);
    }

    /// Drains the write pool: a failure rolls the optimistic value back
    /// (the old mutation's `onError`) and throws.
    fn drain_writes(&mut self, effects: &mut Vec<SettingsSurfaceEffect>) {
        let mut completed = Vec::new();
        let mut rollbacks: Vec<(WriteKind, String)> = Vec::new();
        let writes = self.writes_mut();
        for index in 0..writes.len() {
            let (write, later) = writes[index..].split_first_mut().unwrap();
            while let Ok(event) = write.rx.try_recv() {
                let TaskEvent::Finished(result) = event else {
                    continue;
                };
                completed.push(index);
                if let Err(err) = result {
                    if let Some(next) = later.iter_mut().find(|next| next.kind == write.kind) {
                        next.previous.clone_from(&write.previous);
                        effects.push(SettingsSurfaceEffect::Thrown(err));
                        continue;
                    }
                    rollbacks.push((write.kind, write.previous.clone()));
                    if matches!(
                        write.kind,
                        WriteKind::Language | WriteKind::Theme | WriteKind::GuiCompact
                    ) {
                        // The old rollback also restored the applied UI.
                        match write.kind {
                            WriteKind::Language => effects
                                .push(SettingsSurfaceEffect::Language(write.previous.clone())),
                            WriteKind::Theme => {
                                effects.push(SettingsSurfaceEffect::Theme(write.previous.clone()))
                            }
                            // The old UI sets the `data-compact` attribute
                            // only on success, so a failed write leaves it
                            // untouched; GPUI applies the density
                            // optimistically (like Language/Theme) and
                            // restores it here.
                            _ => effects
                                .push(SettingsSurfaceEffect::Compact(write.previous == "true")),
                        }
                    }
                    effects.push(SettingsSurfaceEffect::Thrown(err));
                }
            }
        }
        for index in completed.into_iter().rev() {
            self.writes_mut().remove(index);
        }
        for (kind, previous) in rollbacks {
            self.rollback_write(kind, &previous);
        }
    }

    /// Restores `previous` into the loaded surface (and, for the mirrored
    /// gui-config fields, the screen's mirror) — the old rollback.
    fn rollback_write(&mut self, kind: WriteKind, previous: &str) {
        match kind {
            WriteKind::Language => *self.language_mut() = previous.to_string(),
            WriteKind::Theme => *self.theme_mut() = previous.to_string(),
            WriteKind::GuiAnimation
            | WriteKind::GuiCompact
            | WriteKind::ShowPrereleasePackages
            | WriteKind::UseOfficialRepository
            | WriteKind::UseCuratedRepository
            | WriteKind::ExcludeVpmPackagesFromBackup
            | WriteKind::UseAlcomForVccProtocol => {
                let value = previous == "true";
                if let Some(data) = self.load_mut().data_mut() {
                    match kind {
                        WriteKind::GuiAnimation => data.gui_animation = value,
                        WriteKind::GuiCompact => data.gui_compact = value,
                        WriteKind::ShowPrereleasePackages => data.show_prerelease_packages = value,
                        WriteKind::UseOfficialRepository => data.use_official_repository = value,
                        WriteKind::UseCuratedRepository => data.use_curated_repository = value,
                        WriteKind::ExcludeVpmPackagesFromBackup => {
                            data.exclude_vpm_packages_from_backup = value
                        }
                        WriteKind::UseAlcomForVccProtocol => {
                            data.use_alcom_for_vcc_protocol = value
                        }
                        _ => {}
                    }
                }
            }
            WriteKind::ReleaseChannel => {
                if let Some(data) = self.load_mut().data_mut() {
                    data.release_channel = previous.to_string();
                }
            }
            WriteKind::BackupFormat => {
                if let Some(data) = self.load_mut().data_mut() {
                    data.backup_format = previous.to_string();
                }
            }
            WriteKind::ProjectListSyncMode => {
                if let Some(data) = self.load_mut().data_mut() {
                    data.project_list_sync_mode = match previous {
                        "ProjectsUnion" => TauriSyncWithLitedbMode::ProjectsUnion,
                        "TrustLitedb" => TauriSyncWithLitedbMode::TrustLitedb,
                        _ => TauriSyncWithLitedbMode::AskForUser,
                    };
                }
            }
            WriteKind::UnityHubAccessMethod => {
                if let Some(data) = self.load_mut().data_mut() {
                    data.unity_hub_access_method = match previous {
                        "CallHub" => UnityHubAccessMethod::CallHub,
                        "CallCli" => UnityHubAccessMethod::CallCli,
                        _ => UnityHubAccessMethod::ReadConfig,
                    };
                }
            }
            WriteKind::Libxml2MissingAction => {
                if let Some(data) = self.load_mut().data_mut() {
                    data.libxml2_missing_action = match previous {
                        "UseBundled" => Libxml2MissingAction::UseBundled,
                        "Ignore" => Libxml2MissingAction::Ignore,
                        _ => Libxml2MissingAction::Ask,
                    };
                }
            }
        }
    }

    /// Raises the picker effect for `kind`.
    fn pick(&mut self, kind: PickKind) {
        self.effects_mut().push(SettingsSurfaceEffect::Pick(kind));
    }
}
