/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Operations over the environment settings.
//!
//! These functions take the state caches and the environment io as plain
//! arguments; the Tauri commands in `vrc-get-gui` are thin adapters over
//! them. The file-picker dialogs stay in the GUIs: the `apply_picked_*`
//! functions here receive the already-picked path and write it to the
//! settings. `pick_unity` additionally invokes Unity to read its version,
//! which is OS integration owned by the GUIs; its database-registration half
//! is [`add_unity_installation`] here.

use crate::config::{Libxml2MissingAction, UnityHubAccessMethod};
use crate::error::RustError;
use crate::state::{GuiConfigState, PackagesState, SettingsState};
use crate::unity_dependency::libxml2;
use indexmap::IndexMap;
use log::info;
use serde::{Deserialize, Serialize};
use std::io;
use vrc_get_vpm::environment::{
    SyncWithLitedbMode, VccDatabaseConnection, find_unity_cli, find_unity_hub,
};
use vrc_get_vpm::io::DefaultEnvironmentIo;
use vrc_get_vpm::version::UnityVersion;
use vrc_get_vpm::{
    VRCHAT_RECOMMENDED_2022_UNITY, VRCHAT_RECOMMENDED_2022_UNITY_HUB_LINK,
    VRCHAT_RECOMMENDED_6000_0_UNITY, VRCHAT_RECOMMENDED_6000_0_UNITY_HUB_LINK,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriUnityVersions {
    pub unity_paths: Vec<(String, String, bool)>,
    pub recommended_version: String,
    pub install_recommended_version_link: String,
    pub recommended_6000_0_version: String,
    pub install_recommended_6000_0_version_link: String,
}

/// Collects the `(path, version, loaded_from_hub)` tuples of every Unity
/// installation known to the VCC database.
fn collect_unity_paths(connection: &VccDatabaseConnection) -> Vec<(String, String, bool)> {
    connection
        .get_unity_installations()
        .into_iter()
        .filter_map(|unity| {
            Some((
                unity.path()?.to_string(),
                unity.version()?.to_string(),
                unity.loaded_from_hub(),
            ))
        })
        .collect()
}

/// Returns the Unity installations known to the VCC database together with
/// the recommended VRChat Unity versions.
pub async fn get_unity_versions(
    io: &DefaultEnvironmentIo,
) -> Result<TauriUnityVersions, RustError> {
    let connection = VccDatabaseConnection::connect(io).await?;

    let unity_paths = collect_unity_paths(&connection);

    Ok(TauriUnityVersions {
        unity_paths,
        recommended_version: VRCHAT_RECOMMENDED_2022_UNITY.to_string(),
        install_recommended_version_link: VRCHAT_RECOMMENDED_2022_UNITY_HUB_LINK.to_string(),
        recommended_6000_0_version: VRCHAT_RECOMMENDED_6000_0_UNITY.to_string(),
        install_recommended_6000_0_version_link: VRCHAT_RECOMMENDED_6000_0_UNITY_HUB_LINK
            .to_string(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriEnvironmentSettings {
    pub default_project_path: String,
    pub project_backup_path: String,
    pub unity_hub: String,
    pub unity_cli: Option<String>,
    pub unity_paths: Vec<(String, String, bool)>,
    pub show_prerelease_packages: bool,
    pub use_official_repository: bool,
    pub use_curated_repository: bool,
    pub backup_format: String,
    pub release_channel: String,
    pub use_alcom_for_vcc_protocol: bool,
    pub default_unity_arguments: Option<Vec<String>>,
    pub unity_environment_variables: IndexMap<String, String>,
    pub gui_animation: bool,
    pub gui_compact: bool,
    pub unity_hub_access_method: UnityHubAccessMethod,
    pub exclude_vpm_packages_from_backup: bool,
    pub project_list_sync_mode: TauriSyncWithLitedbMode,
    pub libxml2_missing_action: Libxml2MissingAction,
    pub libxml2_bundled_available: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TauriSyncWithLitedbMode {
    ProjectsUnion,
    AskForUser,
    TrustLitedb,
}

impl From<SyncWithLitedbMode> for TauriSyncWithLitedbMode {
    fn from(mode: SyncWithLitedbMode) -> Self {
        match mode {
            SyncWithLitedbMode::ProjectsUnion => TauriSyncWithLitedbMode::ProjectsUnion,
            SyncWithLitedbMode::AskForUser => TauriSyncWithLitedbMode::AskForUser,
            SyncWithLitedbMode::TrustLitedb => TauriSyncWithLitedbMode::TrustLitedb,
        }
    }
}

impl From<TauriSyncWithLitedbMode> for SyncWithLitedbMode {
    fn from(mode: TauriSyncWithLitedbMode) -> Self {
        match mode {
            TauriSyncWithLitedbMode::ProjectsUnion => SyncWithLitedbMode::ProjectsUnion,
            TauriSyncWithLitedbMode::AskForUser => SyncWithLitedbMode::AskForUser,
            TauriSyncWithLitedbMode::TrustLitedb => SyncWithLitedbMode::TrustLitedb,
        }
    }
}

/// Returns the whole environment settings surface for the UIs.
pub async fn get_settings(
    settings: &SettingsState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
) -> Result<TauriEnvironmentSettings, RustError> {
    let backup_format;
    let release_channel;
    let use_alcom_for_vcc_protocol;
    let default_unity_arguments;
    let unity_environment_variables;
    let unity_paths;
    let unity_hub;
    let default_project_path;
    let project_backup_path;
    let show_prerelease_packages;
    let use_official_repository;
    let use_curated_repository;
    let gui_animation;
    let gui_compact;
    let unity_hub_access_method;
    let exclude_vpm_packages_from_backup;
    let libxml2_missing_action;
    let project_list_sync_mode;

    {
        let config = config.get();
        backup_format = config.backup_format.to_string();
        release_channel = config.release_channel.to_string();
        use_alcom_for_vcc_protocol = config.use_alcom_for_vcc_protocol;
        default_unity_arguments = config.default_unity_arguments.clone();
        unity_environment_variables = config.unity_environment_variables.clone();
        gui_animation = config.gui_animation;
        gui_compact = config.gui_compact;
        unity_hub_access_method = config.unity_hub_access_method;
        exclude_vpm_packages_from_backup = config.exclude_vpm_packages_from_backup;
        libxml2_missing_action = config.libxml2_missing_action;
    }

    {
        let connection = VccDatabaseConnection::connect(io).await?;

        unity_paths = collect_unity_paths(&connection);
    }

    {
        let mut settings = settings.load_mut(io).await?;

        // The stored path may point to a Hub installation that was moved.
        // Report only a detected installation but retain the user's preference.
        unity_hub = find_unity_hub(&mut settings, io).await?.unwrap_or_default();
        default_project_path = crate::utils::default_project_path(&mut settings).to_string();
        project_backup_path = crate::utils::project_backup_path(&mut settings).to_string();
        show_prerelease_packages = settings.show_prerelease_packages();
        project_list_sync_mode = settings.project_list_sync_mode().into();
        use_official_repository = !settings.ignore_official_repository();
        use_curated_repository = !settings.ignore_curated_repository();

        settings.save().await?;
    }

    let unity_cli = unity_cli_path(config, io).await?;

    Ok(TauriEnvironmentSettings {
        default_project_path,
        project_backup_path,
        unity_hub,
        unity_cli,
        unity_paths,
        show_prerelease_packages,
        use_official_repository,
        use_curated_repository,
        backup_format,
        release_channel,
        use_alcom_for_vcc_protocol,
        default_unity_arguments,
        unity_environment_variables,
        gui_animation,
        gui_compact,
        unity_hub_access_method,
        exclude_vpm_packages_from_backup,
        project_list_sync_mode,
        libxml2_missing_action,
        libxml2_bundled_available: libxml2::bundled_available(),
    })
}

/// Writes the Unity Hub path picked by the GUI's file dialog.
pub async fn apply_picked_unity_hub(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    path: &str,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_unity_hub_path(path);
    settings.save().await?;
    Ok(())
}

/// Writes the default project path picked by the GUI's folder dialog.
pub async fn apply_picked_project_default_path(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    dir: &str,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_default_project_path(dir);
    settings.save().await?;
    Ok(())
}

/// Writes the project backup path picked by the GUI's folder dialog.
pub async fn apply_picked_project_backup_path(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    dir: &str,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_project_backup_path(dir);
    settings.save().await?;
    Ok(())
}
/// The outcome of registering a picked Unity installation in the VCC database.
///
/// The GUIs map this to their picker-result enums; the `NoFolderSelected`
/// state belongs to the file dialog itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddUnityInstallationOutcome {
    InvalidSelection,
    AlreadyAdded,
    Successful,
}

/// Registers the Unity installation at `path`, reporting `unity_version`, in
/// the VCC database.
///
/// This is the database-registration half of the `pick_unity` flow; reading
/// the version with `call_unity_for_version` and the file picker stay in the
/// GUIs.
pub async fn add_unity_installation(
    io: &DefaultEnvironmentIo,
    path: &str,
    unity_version: UnityVersion,
) -> Result<AddUnityInstallationOutcome, RustError> {
    let _write = crate::state::database_write(io).await?;
    let mut connection = VccDatabaseConnection::connect(io).await?;

    for x in connection.get_unity_installations() {
        if x.path() == Some(path) {
            return Ok(AddUnityInstallationOutcome::AlreadyAdded);
        }
    }

    match connection.add_unity_installation(path, unity_version) {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            return Ok(AddUnityInstallationOutcome::InvalidSelection);
        }
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }

    connection.save(io).await?;

    Ok(AddUnityInstallationOutcome::Successful)
}

/// Use the same executable for the Settings display and Hub refresh.
pub(crate) async fn unity_cli_path(
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
) -> std::io::Result<Option<String>> {
    let path = config.get().gpui.unity_cli_path.clone();
    if path.is_some() {
        return Ok(path);
    }
    find_unity_cli(io).await
}

/// Forget a manually added editor without touching its files. Re-check the
/// source and version in case Hub discovered it while confirmation was open.
pub async fn remove_manual_unity(
    io: &DefaultEnvironmentIo,
    path: &str,
    version: &str,
) -> Result<(), RustError> {
    let _write = crate::state::database_write(io).await?;
    let mut connection = VccDatabaseConnection::connect(io).await?;
    let editor = connection
        .get_unity_installations()
        .into_iter()
        .find(|item| {
            !item.loaded_from_hub()
                && item.path() == Some(path)
                && item.version().is_some_and(|v| v.to_string() == version)
        })
        .ok_or_else(|| {
            RustError::unrecoverable_str(
                "This manual editor has changed. Reload the editor list and try again.",
            )
        })?;
    connection.remove_unity_installation(&editor);
    connection.save(io).await?;
    Ok(())
}

/// Sets whether prerelease packages are shown.
pub async fn set_show_prerelease_packages(
    io: &DefaultEnvironmentIo,
    settings: &SettingsState,
    value: bool,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_show_prerelease_packages(value);
    settings.save().await?;
    Ok(())
}

/// Sets whether the official VRChat repository is used, clearing the package
/// cache when it changes.
pub async fn set_use_official_repository(
    io: &DefaultEnvironmentIo,
    settings: &SettingsState,
    packages: &PackagesState,
    value: bool,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_ignore_official_repository(!value);
    settings.save().await?;
    packages.clear_cache();

    Ok(())
}

/// Sets whether the curated VRChat repository is used, clearing the package
/// cache when it changes.
pub async fn set_use_curated_repository(
    io: &DefaultEnvironmentIo,
    settings: &SettingsState,
    packages: &PackagesState,
    value: bool,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_ignore_curated_repository(!value);
    settings.save().await?;
    packages.clear_cache();

    Ok(())
}

/// Sets the project backup format.
pub async fn set_backup_format(
    config: &GuiConfigState,
    backup_format: String,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.backup_format = backup_format;
    config.save().await?;
    Ok(())
}

/// Sets whether VPM packages are excluded from project backups.
pub async fn set_exclude_vpm_packages_from_backup(
    config: &GuiConfigState,
    exclude_vpm_packages_from_backup: bool,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.exclude_vpm_packages_from_backup = exclude_vpm_packages_from_backup;
    config.save().await?;
    Ok(())
}

/// Sets the release channel.
pub async fn set_release_channel(
    config: &GuiConfigState,
    release_channel: String,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.release_channel = release_channel;
    config.save().await?;
    Ok(())
}

/// Sets whether ALCOM registers itself for the `vcc://` protocol.
///
/// The actual protocol (deep-link) registration is OS integration owned by
/// the GUIs; this only persists the preference.
pub async fn set_use_alcom_for_vcc_protocol(
    config: &GuiConfigState,
    use_alcom_for_vcc_protocol: bool,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    info!("setting use_alcom_for_vcc_protocol to {use_alcom_for_vcc_protocol}");
    config.use_alcom_for_vcc_protocol = use_alcom_for_vcc_protocol;
    config.save().await?;
    Ok(())
}

/// Returns the default Unity launch arguments, falling back to the compiled
/// default when the user has not configured any.
pub fn get_default_unity_arguments(config: &GuiConfigState) -> Result<Vec<String>, RustError> {
    Ok(config
        .get()
        .default_unity_arguments
        .clone()
        .unwrap_or_else(|| {
            super::DEFAULT_UNITY_ARGUMENTS
                .iter()
                .copied()
                .map(String::from)
                .collect::<Vec<String>>()
        }))
}

/// Sets the default Unity launch arguments.
pub async fn set_default_unity_arguments(
    config: &GuiConfigState,
    default_unity_arguments: Option<Vec<String>>,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.default_unity_arguments = default_unity_arguments;
    config.save().await?;
    Ok(())
}

/// Sets how the project list is synchronized with the VCC LiteDB.
pub async fn set_project_list_sync_mode(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    project_list_sync_mode: TauriSyncWithLitedbMode,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    settings.set_project_list_sync_mode(project_list_sync_mode.into());
    settings.save().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::test_util::temp_env;
    use vrc_get_vpm::version::UnityVersion;

    #[tokio::test]
    async fn a_late_preference_change_cannot_be_overwritten_by_a_window_save() {
        let (dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let mut edit = config.load_mut().await.unwrap();
        edit.window_size.width = 960;
        let path = dir.path().join("vrc-get/gui-config.json");
        std::fs::write(&path, r#"{"theme":"light","newOption":true}"#).unwrap();
        assert_eq!(
            edit.save().await.unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        set_backup_format(&config, "zip-store".into())
            .await
            .unwrap();
        let reopened = GuiConfigState::new_load(&io).await.unwrap();
        assert_eq!(reopened.get().theme, "light");
        assert_eq!(reopened.get().other["newOption"], true);
    }

    #[tokio::test]
    async fn external_edits_during_a_settings_save_are_kept_on_retry() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let mut draft = settings.load_mut(&io).await.unwrap();
        draft.set_show_prerelease_packages(true);
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"projectBackupPath":"new-folder"}"#,
        )
        .unwrap();
        assert_eq!(
            draft.save().await.unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );

        set_show_prerelease_packages(&io, &settings, true)
            .await
            .unwrap();
        let fresh = SettingsState::new();
        let saved = fresh.load(&io).await.unwrap();
        assert!(saved.show_prerelease_packages());
        assert_eq!(saved.project_backup_path(), Some("new-folder"));
    }

    #[tokio::test]
    async fn overlapping_preference_writes_keep_both_edits() {
        let (_dir, io) = temp_env();
        let first = GuiConfigState::new_load(&io).await.unwrap();
        let second = GuiConfigState::new_load(&io).await.unwrap();
        let (format, exclude) = tokio::join!(
            set_backup_format(&first, "zip-store".into()),
            set_exclude_vpm_packages_from_backup(&second, true),
        );
        format.unwrap();
        exclude.unwrap();
        let saved = GuiConfigState::new_load(&io).await.unwrap();
        assert!(saved.get().exclude_vpm_packages_from_backup);
        assert_eq!(saved.get().backup_format, "zip-store");
    }

    #[tokio::test]
    async fn a_broken_native_file_does_not_prevent_startup_or_change_shared_preferences() {
        let (dir, io) = temp_env();
        let folder = dir.path().join("vrc-get");
        std::fs::create_dir_all(&folder).unwrap();
        let shared = folder.join("gui-config.json");
        let native = folder.join("gpui-config.json");
        let original = r#"{"theme":"light"}"#;
        let broken = r#"{"projectLibrary":"#;
        std::fs::write(&shared, original).unwrap();
        std::fs::write(&native, broken).unwrap();

        let state = GuiConfigState::new_load(&io).await.unwrap();
        assert_eq!(state.get().theme, "light");
        let mut edit = state.load_mut().await.unwrap();
        edit.gpui.unity_cli_path = Some("/editors/cli".into());
        edit.save().await.unwrap();
        assert_eq!(std::fs::read_to_string(shared).unwrap(), original);
        let saved = GuiConfigState::new_load(&io).await.unwrap();
        assert_eq!(
            saved.get().gpui.unity_cli_path.as_deref(),
            Some("/editors/cli")
        );
        let backup = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("gpui-config.json.bak.")
            })
            .unwrap();
        assert_eq!(std::fs::read_to_string(backup.path()).unwrap(), broken);
    }

    #[tokio::test]
    async fn a_partial_shared_file_stays_in_place_until_the_other_writer_finishes() {
        let (dir, io) = temp_env();
        let path = dir.path().join("vrc-get/gui-config.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let partial = r#"{"theme":"#;
        std::fs::write(&path, partial).unwrap();
        let state = GuiConfigState::new_load(&io).await.unwrap();
        assert!(set_backup_format(&state, "zip-store".into()).await.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), partial);

        std::fs::write(&path, r#"{"theme":"light"}"#).unwrap();
        set_backup_format(&state, "zip-store".into()).await.unwrap();
        assert_eq!(state.get().theme, "light");
        assert_eq!(state.get().backup_format, "zip-store");
    }

    #[tokio::test]
    async fn a_window_save_by_alcom_keeps_the_native_layout_and_cover_paths() {
        let (dir, io) = temp_env();
        let path = dir.path().join("vrc-get/gui-config.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Older GPUI builds stored these preferences in the shared file.
        std::fs::write(
            &path,
            r#"{
            "theme":"dark", "unityCliPath":"/editors/cli",
            "projectLibrary":{"view":"Split","covers":{"Avatar":"sunset.png"}}
        }"#,
        )
        .unwrap();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        // ALCOM rewrites this file without the keys it doesn't recognize.
        std::fs::write(
            &path,
            r#"{"theme":"light","windowSize":{"width":1100,"height":740}}"#,
        )
        .unwrap();
        set_backup_format(&config, "zip-store".into())
            .await
            .unwrap();
        let saved = GuiConfigState::new_load(&io).await.unwrap();
        let saved = saved.get();
        assert_eq!(saved.theme, "light");
        assert_eq!(saved.backup_format, "zip-store");
        let library = saved.gpui.project_library.as_ref().unwrap();
        assert_eq!(library.view, crate::config::LibraryView::Split);
        assert_eq!(library.covers["Avatar"], "sunset.png");
        assert_eq!(saved.gpui.unity_cli_path.as_deref(), Some("/editors/cli"));
    }

    #[tokio::test]
    async fn get_settings_reports_defaults_in_a_fresh_environment() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        let s = get_settings(&settings, &config, &io).await.unwrap();

        // the default project/backup paths are filled in under the home dir
        assert!(!s.default_project_path.is_empty());
        assert!(!s.project_backup_path.is_empty());
        // the VCC database is rooted in the temp environment, so no Unity is known
        assert!(s.unity_paths.is_empty());
        assert!(!s.show_prerelease_packages);
        assert!(s.use_official_repository);
        assert!(s.use_curated_repository);
        // SyncWithLitedbMode::default() is AskForUser
        assert!(matches!(
            s.project_list_sync_mode,
            TauriSyncWithLitedbMode::AskForUser
        ));
        // get_settings returns the raw config value; the compiled-default fallback
        // lives in get_default_unity_arguments, so this is None until configured.
        assert_eq!(s.default_unity_arguments, None);
    }

    #[tokio::test]
    async fn set_show_prerelease_packages_roundtrips() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();

        set_show_prerelease_packages(&io, &settings, true)
            .await
            .unwrap();
        {
            let loaded = settings.load(&io).await.unwrap();
            assert!(loaded.show_prerelease_packages());
        }

        set_show_prerelease_packages(&io, &settings, false)
            .await
            .unwrap();

        let reloaded = SettingsState::new();
        let loaded = reloaded.load(&io).await.unwrap();
        assert!(!loaded.show_prerelease_packages());
    }

    #[tokio::test]
    async fn set_repository_flags_persist_ignore_flags() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();
        let packages = PackagesState::new();

        // turning the official repository off must persist ignore_official = true
        set_use_official_repository(&io, &settings, &packages, false)
            .await
            .unwrap();
        {
            let loaded = settings.load(&io).await.unwrap();
            assert!(loaded.ignore_official_repository());
            assert!(!loaded.ignore_curated_repository());
        }

        set_use_curated_repository(&io, &settings, &packages, false)
            .await
            .unwrap();

        let reloaded = SettingsState::new();
        let loaded = reloaded.load(&io).await.unwrap();
        assert!(loaded.ignore_official_repository());
        assert!(loaded.ignore_curated_repository());
    }

    #[tokio::test]
    async fn rechecking_removed_unity_hub_does_not_report_the_stale_path() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let hub = dir.path().join("Unity Hub");
        std::fs::write(&hub, "").unwrap();
        let path = hub.to_str().unwrap();
        apply_picked_unity_hub(&settings, &io, path).await.unwrap();
        let found = get_settings(&settings, &config, &io).await.unwrap();
        assert_eq!(found.unity_hub, path);
        std::fs::remove_file(&hub).unwrap();
        let rechecked = get_settings(&settings, &config, &io).await.unwrap();
        // Another valid installation may be available in a default location.
        assert_ne!(rechecked.unity_hub, path);
    }

    #[tokio::test]
    async fn apply_picked_paths_write_settings() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();

        apply_picked_unity_hub(&settings, &io, "/opt/Unity Hub")
            .await
            .unwrap();
        apply_picked_project_default_path(&settings, &io, "/home/user/Projects")
            .await
            .unwrap();
        apply_picked_project_backup_path(&settings, &io, "/home/user/Backups")
            .await
            .unwrap();

        let settings = settings.load(&io).await.unwrap();
        assert_eq!(settings.unity_hub_path(), "/opt/Unity Hub");
        assert_eq!(settings.default_project_path(), Some("/home/user/Projects"));
        assert_eq!(settings.project_backup_path(), Some("/home/user/Backups"));
    }

    #[tokio::test]
    async fn default_unity_arguments_fall_back_to_compiled_default() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        // unset: falls back to DEFAULT_UNITY_ARGUMENTS (empty)
        assert_eq!(
            get_default_unity_arguments(&config).unwrap(),
            Vec::<String>::new()
        );

        set_default_unity_arguments(&config, Some(vec!["-batchmode".to_string()]))
            .await
            .unwrap();
        assert_eq!(
            get_default_unity_arguments(&config).unwrap(),
            vec!["-batchmode".to_string()]
        );

        // setting None restores the fallback
        set_default_unity_arguments(&config, None).await.unwrap();
        assert_eq!(
            get_default_unity_arguments(&config).unwrap(),
            Vec::<String>::new()
        );
    }

    #[tokio::test]
    async fn set_project_list_sync_mode_roundtrips() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();

        set_project_list_sync_mode(&settings, &io, TauriSyncWithLitedbMode::TrustLitedb)
            .await
            .unwrap();
        let settings = settings.load(&io).await.unwrap();
        assert!(matches!(
            settings.project_list_sync_mode(),
            SyncWithLitedbMode::TrustLitedb
        ));
    }

    #[tokio::test]
    async fn use_alcom_for_vcc_protocol_persists_without_deep_link() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        set_use_alcom_for_vcc_protocol(&config, true).await.unwrap();
        assert!(config.get().use_alcom_for_vcc_protocol);

        set_use_alcom_for_vcc_protocol(&config, false)
            .await
            .unwrap();
        assert!(!config.get().use_alcom_for_vcc_protocol);
    }

    #[test]
    fn sync_mode_conversions_are_bijective() {
        for mode in [
            SyncWithLitedbMode::ProjectsUnion,
            SyncWithLitedbMode::AskForUser,
            SyncWithLitedbMode::TrustLitedb,
        ] {
            let tauri: TauriSyncWithLitedbMode = mode.into();
            let back: SyncWithLitedbMode = tauri.into();
            assert!(matches!(
                (mode, back),
                (
                    SyncWithLitedbMode::ProjectsUnion,
                    SyncWithLitedbMode::ProjectsUnion
                ) | (
                    SyncWithLitedbMode::AskForUser,
                    SyncWithLitedbMode::AskForUser
                ) | (
                    SyncWithLitedbMode::TrustLitedb,
                    SyncWithLitedbMode::TrustLitedb
                )
            ));
        }
    }

    #[tokio::test]
    async fn get_unity_versions_reports_recommended_constants() {
        let (_dir, io) = temp_env();

        let versions = get_unity_versions(&io).await.unwrap();

        // the VCC database is rooted in the temp environment, so no Unity install is known
        assert!(versions.unity_paths.is_empty());
        assert_eq!(
            versions.recommended_version,
            VRCHAT_RECOMMENDED_2022_UNITY.to_string()
        );
        assert_eq!(
            versions.install_recommended_version_link,
            VRCHAT_RECOMMENDED_2022_UNITY_HUB_LINK.to_string()
        );
        assert_eq!(
            versions.recommended_6000_0_version,
            VRCHAT_RECOMMENDED_6000_0_UNITY.to_string()
        );
        assert_eq!(
            versions.install_recommended_6000_0_version_link,
            VRCHAT_RECOMMENDED_6000_0_UNITY_HUB_LINK.to_string()
        );
    }

    #[tokio::test]
    async fn set_backup_format_roundtrips() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        set_backup_format(&config, "7z".to_string()).await.unwrap();
        assert_eq!(config.get().backup_format, "7z");

        set_backup_format(&config, "zip".to_string()).await.unwrap();
        assert_eq!(config.get().backup_format, "zip");
    }

    #[tokio::test]
    async fn set_release_channel_roundtrips() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        set_release_channel(&config, "nightly".to_string())
            .await
            .unwrap();
        assert_eq!(config.get().release_channel, "nightly");
    }

    #[tokio::test]
    async fn set_exclude_vpm_packages_from_backup_roundtrips() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        assert!(!config.get().exclude_vpm_packages_from_backup);
        set_exclude_vpm_packages_from_backup(&config, true)
            .await
            .unwrap();
        assert!(config.get().exclude_vpm_packages_from_backup);
    }

    #[tokio::test]
    async fn removing_manual_editors_rechecks_the_source_and_never_touches_files() {
        let (dir, io) = temp_env();
        let editor = dir.path().join("Unity");
        std::fs::write(&editor, "an editor").unwrap();
        let path = editor.to_str().unwrap();
        let version = UnityVersion::parse("2022.3.6f1").unwrap();
        add_unity_installation(&io, path, version).await.unwrap();
        assert!(remove_manual_unity(&io, path, "2019.4.31f1").await.is_err());
        remove_manual_unity(&io, path, "2022.3.6f1").await.unwrap();
        assert!(
            get_unity_versions(&io)
                .await
                .unwrap()
                .unity_paths
                .is_empty()
        );
        assert_eq!(std::fs::read(&editor).unwrap(), b"an editor");
        {
            let mut db = VccDatabaseConnection::connect(&io).await.unwrap();
            db.update_unity_from_unity_hub_and_fs(&[(version, editor.clone())], &io)
                .await
                .unwrap();
            db.save(&io).await.unwrap();
        }
        assert!(remove_manual_unity(&io, path, "2022.3.6f1").await.is_err());
        let editors = get_unity_versions(&io).await.unwrap().unity_paths;
        assert_eq!(editors, vec![(path.to_owned(), "2022.3.6f1".into(), true)]);
    }

    #[tokio::test]
    async fn cli_override_survives_reload_and_can_return_to_discovery() {
        let (dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let detected = find_unity_cli(&io).await.unwrap();
        assert_eq!(unity_cli_path(&config, &io).await.unwrap(), detected);
        let selected = dir.path().join("My Unity CLI").to_str().unwrap().to_owned();
        {
            let mut guard = config.load_mut().await.unwrap();
            guard.gpui.unity_cli_path = Some(selected.clone());
            guard.save().await.unwrap();
        }
        let config = GuiConfigState::new_load(&io).await.unwrap();
        assert_eq!(unity_cli_path(&config, &io).await.unwrap(), Some(selected));
        {
            let mut guard = config.load_mut().await.unwrap();
            guard.gpui.unity_cli_path = None;
            guard.save().await.unwrap();
        }
        assert_eq!(unity_cli_path(&config, &io).await.unwrap(), detected);
    }

    #[tokio::test]
    async fn add_unity_installation_registers_the_installation() {
        let (_dir, io) = temp_env();
        let version = UnityVersion::parse("2022.3.6f1").unwrap();
        let path = if cfg!(windows) {
            r"C:\Program Files\Unity\2022.3.6f1\Editor\Unity.exe"
        } else {
            "/opt/Unity/2022.3.6f1/Editor/Unity"
        };

        // a new absolute path registers successfully
        let outcome = add_unity_installation(&io, path, version).await.unwrap();
        assert_eq!(outcome, AddUnityInstallationOutcome::Successful);

        // the installation is recorded in the database. NOTE: the connection
        // must be dropped before connecting again; on non-Windows the VCC
        // database lock is a process-global mutex, so two live connections in
        // the same task deadlock.
        {
            let connection = VccDatabaseConnection::connect(&io).await.unwrap();
            let installations = connection.get_unity_installations();
            let paths = installations
                .iter()
                .filter_map(|x| x.path())
                .collect::<Vec<_>>();
            assert_eq!(paths, vec![path]);
        }

        // the same path again is reported as already added
        let outcome = add_unity_installation(&io, path, version).await.unwrap();
        assert_eq!(outcome, AddUnityInstallationOutcome::AlreadyAdded);

        // a relative path is rejected as an invalid selection
        let outcome = add_unity_installation(&io, "Unity/Editor/Unity", version)
            .await
            .unwrap();
        assert_eq!(outcome, AddUnityInstallationOutcome::InvalidSelection);
    }
}
