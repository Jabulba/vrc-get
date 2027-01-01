/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Operations over a single Unity project: package install/remove/resolve,
//! pending-change apply/clear, Unity migration, and the per-project fields
//! (custom Unity args, Unity path, display name).
//!
//! These functions take the state caches and the environment io as plain
//! arguments; the Tauri commands in `vrc-get-gui` are thin adapters over
//! them. The OS-integration commands that launch or track the Unity process
//! (`project_open_unity`, `project_unity_status`, `project_bring_unity_to_front`,
//! `project_call_unity_for_migration`) and `project_create_backup` stay in the
//! GUIs: they belong to the OS-integration ticket (#004) or are outside this
//! ticket's operation list.

use crate::dto::TauriBasePackageInfo;
use crate::error::RustError;
use crate::state::{
    ChangesState, GuiConfigState, PackageUpdateListener, PackagesState, SettingsState,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use vrc_get_vpm::environment::{
    PackageCollection, PackageInstaller, ProjectManagement, RealProjectInformation,
    ValidRealProjectInformation,
};
use vrc_get_vpm::io::{DefaultEnvironmentIo, IoTrait};
use vrc_get_vpm::unity_project::pending_project_changes::{
    ConflictInfo, PackageChange, RemoveReason,
};
use vrc_get_vpm::unity_project::{AddPackageOperation, PendingProjectChanges, UnityMigration};
use vrc_get_vpm::version::{StrictEqVersion, Version};

use super::{load_project, update_project_last_modified};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriProjectDetails {
    pub unity: (u16, u8),
    pub unity_str: String,
    pub unity_revision: Option<String>,
    pub installed_packages: Vec<(String, TauriBasePackageInfo)>,
    pub should_resolve: bool,
    pub display_name: Option<String>,
}

/// Loads the Unity project at `project_path` and returns its details.
pub async fn get_project_details(project_path: String) -> Result<TauriProjectDetails, RustError> {
    let unity_project = load_project(project_path).await?;

    Ok(TauriProjectDetails {
        unity: (
            unity_project.unity_version().major(),
            unity_project.unity_version().minor(),
        ),
        unity_str: unity_project.unity_version().to_string(),
        unity_revision: unity_project.unity_revision().map(|x| x.to_string()),
        installed_packages: unity_project
            .installed_packages()
            .map(|(k, p)| (k.to_string(), TauriBasePackageInfo::new(p)))
            .collect(),
        should_resolve: unity_project.should_resolve(),
        display_name: unity_project.detect_display_name().await,
    })
}

#[derive(Debug, Serialize)]
pub struct TauriPendingProjectChanges {
    pub changes_version: u32,
    pub package_changes: Vec<(String, TauriPackageChange)>,

    pub remove_legacy_files: Vec<String>,
    pub remove_legacy_folders: Vec<String>,

    pub conflicts: Vec<(String, TauriConflictInfo)>,

    pub skipped_missing: Vec<(String, String)>,
}

impl TauriPendingProjectChanges {
    pub fn new(version: u32, changes: &PendingProjectChanges) -> Self {
        TauriPendingProjectChanges {
            changes_version: version,
            package_changes: changes
                .package_changes()
                .iter()
                .filter_map(|(name, change)| Some((name.to_string(), change.try_into().ok()?)))
                .collect(),
            remove_legacy_files: changes
                .remove_legacy_files()
                .iter()
                .map(|(x, _)| x.to_string_lossy().into_owned())
                .collect(),
            remove_legacy_folders: changes
                .remove_legacy_folders()
                .iter()
                .map(|(x, _)| x.to_string_lossy().into_owned())
                .collect(),
            conflicts: changes
                .conflicts()
                .iter()
                .map(|(name, info)| (name.to_string(), info.into()))
                .collect(),
            skipped_missing: changes
                .skipped_missing()
                .iter()
                .map(|(name, version)| (name.to_string(), version.to_string()))
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub enum TauriPackageChange {
    InstallNew(Box<TauriBasePackageInfo>),
    Remove(TauriRemoveReason),
}

impl TryFrom<&PackageChange<'_>> for TauriPackageChange {
    type Error = ();

    fn try_from(value: &PackageChange) -> Result<Self, ()> {
        Ok(match value {
            PackageChange::Install(install) => TauriPackageChange::InstallNew(
                TauriBasePackageInfo::new(install.install_package().ok_or(())?.package_json())
                    .into(),
            ),
            PackageChange::Remove(remove) => TauriPackageChange::Remove(remove.reason().into()),
        })
    }
}

#[derive(Debug, Serialize)]
pub enum TauriRemoveReason {
    Requested,
    Legacy,
    Unused,
}

impl From<RemoveReason> for TauriRemoveReason {
    fn from(value: RemoveReason) -> Self {
        match value {
            RemoveReason::Requested => Self::Requested,
            RemoveReason::Legacy => Self::Legacy,
            RemoveReason::Unused => Self::Unused,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TauriConflictInfo {
    pub packages: Vec<String>,
    pub unity_conflict: bool,
    pub unlocked_names: Vec<String>,
}

impl From<&ConflictInfo> for TauriConflictInfo {
    fn from(value: &ConflictInfo) -> Self {
        Self {
            packages: value
                .conflicting_packages()
                .iter()
                .map(|x| x.to_string())
                .collect(),
            unity_conflict: value.conflicts_with_unity(),
            unlocked_names: value
                .unlocked_names()
                .iter()
                .map(|x| x.to_string())
                .collect(),
        }
    }
}

macro_rules! changes {
    ($packages_ref: ident, $changes: ident, |$collection: pat_param, $packages: pat_param| $body: expr) => {{
        $changes
            .build_changes(
                &$packages_ref,
                |$collection, $packages| async { Ok($body) },
                TauriPendingProjectChanges::new,
            )
            .await
    }};
    ($packages_ref: ident, $changes: ident, |$collection: pat_param| $body: expr) => {{
        $changes
            .build_changes_no_list(
                &$packages_ref,
                |$collection| async { Ok($body) },
                TauriPendingProjectChanges::new,
            )
            .await
    }};
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TauriPrereleasePreference {
    FollowSettings,
    Stable,
    Prerelease,
}

/// Resolve the specific folder selected in User Packages. A repository or
/// another folder can publish the same ID and version. Do not substitute it.
pub async fn install_user_package(
    settings: &SettingsState,
    packages: &PackagesState,
    changes: &ChangesState,
    io: &DefaultEnvironmentIo,
    project_path: String,
    selected: super::packages::TauriUserPackage,
) -> Result<TauriPendingProjectChanges, RustError> {
    let settings = settings.load(io).await?;
    let Some(packages) = packages.get() else {
        return Err(RustError::unrecoverable_str(
            "The package list changed. Reopen User packages and try again.",
        ));
    };
    changes!(packages, changes, |collection, _| {
        let Some(package) = selected.find_in(collection) else {
            return Err(RustError::unrecoverable_str(
                "The selected package changed or is no longer available.",
            ));
        };
        let project = load_project(project_path).await?;
        if project.get_installed_package(package.name()).is_some() {
            return Err(RustError::unrecoverable_str(
                "This project already has a version of this package. Review it in Manage.",
            ));
        }
        project
            .add_package_request(
                collection,
                &[package],
                AddPackageOperation::AutoDetected,
                settings.show_prerelease_packages(),
            )
            .await?
    })
}

/// Builds the pending changes for installing `installs` into the project.
#[allow(clippy::too_many_arguments)]
pub async fn install_packages(
    settings: &SettingsState,
    packages: &PackagesState,
    changes: &ChangesState,
    io: &DefaultEnvironmentIo,
    project_path: String,
    installs: Vec<(String, String)>,
    prerelease_preference: TauriPrereleasePreference,
) -> Result<TauriPendingProjectChanges, RustError> {
    let settings = settings.load(io).await?;
    let Some(packages) = packages.get() else {
        return Err(RustError::unrecoverable_str(
            "Internal Error: environment version mismatch",
        ));
    };
    let Some(installs) = installs
        .into_iter()
        .map(|(id, v)| Some((id, Version::from_str(&v).ok()?)))
        .collect::<Option<Vec<_>>>()
    else {
        return Err(RustError::unrecoverable_str("bad version file"));
    };

    changes!(packages, changes, |collection, packages| {
        let Some(installing_packages) = installs
            .iter()
            .map(|(id, version)| {
                packages
                    .iter()
                    .find(|&p| {
                        p.name() == id && StrictEqVersion(p.version()) == StrictEqVersion(version)
                    })
                    .copied()
            })
            .collect::<Option<Vec<_>>>()
        else {
            return Err(RustError::unrecoverable_str("some packages not found"));
        };

        let unity_project = load_project(project_path).await?;

        // With prerelease disallowed, the resolver still selects prerelease dependencies
        // when the ranges require them.
        let allow_prerelease = match prerelease_preference {
            TauriPrereleasePreference::FollowSettings => settings.show_prerelease_packages(),
            TauriPrereleasePreference::Stable => false,
            TauriPrereleasePreference::Prerelease => true,
        };

        unity_project
            .add_package_request(
                collection,
                &installing_packages,
                AddPackageOperation::AutoDetected,
                allow_prerelease,
            )
            .await?
    })
}

/// Builds the pending changes for reinstalling `package_ids`, refetching the
/// package cache with `listener` for background updates.
#[allow(clippy::too_many_arguments)]
pub async fn reinstall_packages(
    settings: &SettingsState,
    packages: &PackagesState,
    config: &GuiConfigState,
    changes: &ChangesState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
    package_ids: Vec<String>,
    listener: Arc<dyn PackageUpdateListener>,
) -> Result<TauriPendingProjectChanges, RustError> {
    let packages = packages
        .load_with_listener(settings, io, http, config, listener)
        .await?;

    changes!(packages, changes, |collection| {
        let unity_project = load_project(project_path).await?;

        let package_ids = package_ids.iter().map(|x| x.as_str()).collect::<Vec<_>>();

        unity_project
            .reinstall_request_skipping_installed_missing(collection, &package_ids)
            .await?
    })
}

/// Builds the pending changes for resolving the project, refetching the
/// package cache with `listener` for background updates.
#[allow(clippy::too_many_arguments)]
pub async fn resolve(
    settings: &SettingsState,
    packages: &PackagesState,
    config: &GuiConfigState,
    changes: &ChangesState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
    listener: Arc<dyn PackageUpdateListener>,
) -> Result<TauriPendingProjectChanges, RustError> {
    let packages = packages
        .load_with_listener(settings, io, http, config, listener)
        .await?;
    changes!(packages, changes, |collection| {
        let unity_project = load_project(project_path).await?;

        unity_project
            .resolve_request_skipping_installed_missing(collection)
            .await?
    })
}

/// Builds the pending changes for removing `names` from the project.
pub async fn remove_packages(
    changes_state: &ChangesState,
    project_path: String,
    names: Vec<String>,
) -> Result<TauriPendingProjectChanges, RustError> {
    let unity_project = load_project(project_path).await?;

    let names = names.iter().map(|x| x.as_str()).collect::<Vec<_>>();

    let changes = unity_project.remove_request(&names).await?;

    Ok(changes_state.set(changes, TauriPendingProjectChanges::new))
}

/// Applies the pending changes of `changes_version` to the project.
pub async fn apply_pending_changes(
    changes: &ChangesState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
    changes_version: u32,
) -> Result<(), RustError> {
    crate::state::check_available()?;
    let Some(mut changes) = changes.get_versioned(changes_version) else {
        return Err(RustError::unrecoverable_str("changes version mismatch"));
    };

    let changes = changes.take_changes();

    let installer = PackageInstaller::new(io, Some(http));

    let mut unity_project = load_project(project_path).await?;

    unity_project
        .apply_pending_changes(&installer, changes)
        .await?;

    update_project_last_modified(io, unity_project.project_dir()).await;
    Ok(())
}

/// Clears the cached pending changes.
pub async fn clear_pending_changes(changes: &ChangesState) -> Result<(), RustError> {
    changes.clear_cache();
    Ok(())
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TauriMigrateVrcUnityVersion {
    #[serde(rename = "2022")]
    Unity2022,
    #[serde(rename = "6000.0")]
    Unity6000_0,
}

/// Migrates the project to the VRChat-recommended Unity version.
#[allow(clippy::too_many_arguments)]
pub async fn migrate_vrc_unity(
    settings: &SettingsState,
    packages: &PackagesState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
    version: TauriMigrateVrcUnityVersion,
    listener: Arc<dyn PackageUpdateListener>,
) -> Result<(), RustError> {
    {
        let packages = packages
            .load_with_listener(settings, io, http, config, listener)
            .await?;
        let mut unity_project = load_project(project_path).await?;

        let installer = PackageInstaller::new(io, Some(http));

        let migration = match version {
            TauriMigrateVrcUnityVersion::Unity2022 => UnityMigration::UNITY_2022,
            TauriMigrateVrcUnityVersion::Unity6000_0 => UnityMigration::UNITY_6000_0,
        };

        crate::state::check_available()?;
        unity_project
            .migrate_unity(migration, packages.collection(), &installer)
            .await?;

        update_project_last_modified(io, unity_project.project_dir()).await;

        Ok(())
    }
}

/// Migrates the project from the legacy VCC format to VPM.
#[allow(clippy::too_many_arguments)]
pub async fn migrate_project_to_vpm(
    settings: &SettingsState,
    packages: &PackagesState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
    listener: Arc<dyn PackageUpdateListener>,
) -> Result<(), RustError> {
    let packages = packages
        .load_with_listener(settings, io, http, config, listener)
        .await?;
    migrate_project_to_vpm_with_packages(settings, packages.collection(), io, http, project_path)
        .await
}

/// Convert a legacy SDK3 project using an already loaded repository catalog.
/// This lets callers check that the editor is still closed after fetching it.
pub async fn migrate_project_to_vpm_with_packages(
    settings: &SettingsState,
    packages: &PackageCollection,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    project_path: String,
) -> Result<(), RustError> {
    let settings = settings.load(io).await?;
    let mut unity_project = load_project(project_path).await?;
    let installer = PackageInstaller::new(io, Some(http));

    crate::state::check_available()?;
    unity_project
        .migrate_vpm(packages, &installer, settings.show_prerelease_packages())
        .await?;

    let path = unity_project.project_dir();
    update_project_last_modified(io, path).await;
    // The list throttles filesystem scans. Update just this entry now so the
    // next fetch offers Manage immediately, including for a newly copied project.
    if let Err(err) = sync_migrated_project(io, path).await {
        log::warn!("Migration succeeded but the project list could not be updated: {err:?}");
    }
    Ok(())
}

/// Refresh the migrated project's metadata without waiting for the next library scan.
pub async fn sync_migrated_project(
    io: &DefaultEnvironmentIo,
    path: &Path,
) -> Result<(), RustError> {
    if let Some(info) =
        ValidRealProjectInformation::load_from_fs(io, path.to_string_lossy().into_owned()).await?
    {
        let _write = crate::state::database_write(io).await?;
        ProjectManagement::start_no_migration(io)
            .await?
            .sync_with_real_projects_information(RealProjectInformation::Valid(info))
            .await?;
    }
    Ok(())
}

/// Returns the custom Unity launch arguments of the project, if any.
pub async fn get_custom_unity_args(
    io: &DefaultEnvironmentIo,
    project_path: String,
) -> Result<Option<Vec<String>>, RustError> {
    let projects = ProjectManagement::start_no_migration(io).await?;
    if let Some(project) = projects.find_project(project_path.as_ref())? {
        Ok(project
            .custom_unity_args()
            .map(|x| x.iter().map(ToOwned::to_owned).collect()))
    } else {
        Ok(None)
    }
}

/// Sets the custom Unity launch arguments of the project.
pub async fn set_custom_unity_args(
    io: &DefaultEnvironmentIo,
    project_path: String,
    args: Option<Vec<String>>,
) -> Result<bool, RustError> {
    crate::state::check_available()?;
    let mut projects = ProjectManagement::start_no_migration(io).await?;
    Ok(projects
        .set_custom_unity_args(&project_path, args.as_deref())
        .await?)
}

/// Returns the Unity path configured for the project, if any.
pub async fn get_unity_path(
    io: &DefaultEnvironmentIo,
    project_path: String,
) -> Result<Option<String>, RustError> {
    let projects = ProjectManagement::start_no_migration(io).await?;
    if let Some(project) = projects.find_project(project_path.as_ref())? {
        Ok(project.unity_path().map(ToOwned::to_owned))
    } else {
        Ok(None)
    }
}

/// Sets the Unity path configured for the project.
pub async fn set_unity_path(
    io: &DefaultEnvironmentIo,
    project_path: String,
    unity_path: Option<String>,
) -> Result<bool, RustError> {
    crate::state::check_available()?;
    let mut projects = ProjectManagement::start_no_migration(io).await?;
    Ok(projects
        .set_unity_path(&project_path, unity_path.as_deref())
        .await?)
}

/// Clears the display name of the project and removes the generated name file.
pub async fn clear_display_name(
    io: &DefaultEnvironmentIo,
    project_path: String,
) -> Result<bool, RustError> {
    crate::state::check_available()?;
    let mut projects = ProjectManagement::start_no_migration(io).await?;
    let success = projects.set_display_name(&project_path, None).await?;
    if success {
        let project_name_file =
            Path::new(project_path.as_str()).join("UserSettings/ProjectName.txt");
        io.remove_file(&project_name_file).await?;
    }
    Ok(success)
}

/// Sets the display name of the project and writes the generated name file.
pub async fn set_display_name(
    io: &DefaultEnvironmentIo,
    project_path: String,
    display_name: String,
) -> Result<bool, RustError> {
    crate::state::check_available()?;
    let mut projects = ProjectManagement::start_no_migration(io).await?;
    let success = projects
        .set_display_name(&project_path, Some(&display_name))
        .await?;
    if success {
        let project_name_file =
            Path::new(project_path.as_str()).join("UserSettings/ProjectName.txt");

        if let Some(parent) = project_name_file.parent() {
            io.create_dir_all(parent).await?;
        }
        io.write(&project_name_file, display_name.as_bytes())
            .await?;
    }
    Ok(success)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::test_util::{create_test_project, path_str, temp_env};

    /// Creates a project whose vpm-manifest.json locks `name` at `version`.
    async fn create_project_with_locked_package(
        root: &std::path::Path,
        name: &str,
        package: &str,
        version: &str,
    ) -> std::path::PathBuf {
        let path = create_test_project(root, name).await;
        let manifest = serde_json::json!({
            "dependencies": {},
            "locked": {
                package: {
                    "version": version,
                    "dependencies": {},
                }
            }
        });
        tokio::fs::write(
            path.join("Packages/vpm-manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .await
        .unwrap();
        path
    }

    #[tokio::test]
    async fn project_details_reports_unity_version_and_empty_packages() {
        let (dir, _io) = temp_env();
        let project = create_test_project(dir.path(), "Sample").await;

        let details = get_project_details(path_str(&project)).await.unwrap();

        assert_eq!(details.unity, (2022, 3));
        assert_eq!(details.unity_str, "2022.3.6f1");
        assert_eq!(details.unity_revision.as_deref(), Some("b9e6e7e9fa2d"));
        assert!(details.installed_packages.is_empty());
    }

    #[tokio::test]
    async fn remove_packages_reports_the_removal_change() {
        let (dir, _io) = temp_env();
        let project =
            create_project_with_locked_package(dir.path(), "Sample", "com.example.pkg", "1.0.0")
                .await;
        let changes_state = ChangesState::new();

        let changes = remove_packages(
            &changes_state,
            path_str(&project),
            vec!["com.example.pkg".to_string()],
        )
        .await
        .unwrap();

        assert_eq!(changes.package_changes.len(), 1);
        let (name, change) = &changes.package_changes[0];
        assert_eq!(name, "com.example.pkg");
        assert!(matches!(
            change,
            TauriPackageChange::Remove(TauriRemoveReason::Requested)
        ));
    }

    #[tokio::test]
    async fn apply_pending_changes_rejects_a_stale_version() {
        let (dir, io) = temp_env();
        let project =
            create_project_with_locked_package(dir.path(), "Sample", "com.example.pkg", "1.0.0")
                .await;
        let changes_state = ChangesState::new();

        remove_packages(
            &changes_state,
            path_str(&project),
            vec!["com.example.pkg".to_string()],
        )
        .await
        .unwrap();

        let http = reqwest::Client::new();
        // a version that was never produced errors instead of applying
        let err = apply_pending_changes(&changes_state, &io, &http, path_str(&project), u32::MAX)
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "changes version mismatch"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn clear_pending_changes_drops_the_cached_changes() {
        let (dir, _io) = temp_env();
        let project =
            create_project_with_locked_package(dir.path(), "Sample", "com.example.pkg", "1.0.0")
                .await;
        let changes_state = ChangesState::new();

        let changes = remove_packages(
            &changes_state,
            path_str(&project),
            vec!["com.example.pkg".to_string()],
        )
        .await
        .unwrap();
        assert!(
            changes_state
                .get_versioned(changes.changes_version)
                .is_some()
        );

        clear_pending_changes(&changes_state).await.unwrap();
        assert!(
            changes_state
                .get_versioned(changes.changes_version)
                .is_none()
        );
    }

    #[tokio::test]
    async fn install_packages_requires_a_loaded_package_collection() {
        let (dir, io) = temp_env();
        let project = create_test_project(dir.path(), "Sample").await;
        let settings = SettingsState::new();
        let packages = PackagesState::new(); // not loaded
        let changes = ChangesState::new();

        let err = install_packages(
            &settings,
            &packages,
            &changes,
            &io,
            path_str(&project),
            vec![("com.example.pkg".to_string(), "1.0.0".to_string())],
            TauriPrereleasePreference::FollowSettings,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "Internal Error: environment version mismatch"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn project_fields_default_to_none_for_unregistered_projects() {
        let (dir, io) = temp_env();
        // start_no_migration does not create the env dir (the shipping app has
        // it from initialization); SQLite needs it to open vrc-get/vrc-get.db.
        tokio::fs::create_dir_all(dir.path().join("vrc-get"))
            .await
            .unwrap();
        let project = create_test_project(dir.path(), "Sample").await;

        // an absolute path that is not in the project list
        assert_eq!(
            get_custom_unity_args(&io, path_str(&project))
                .await
                .unwrap(),
            None
        );
        assert_eq!(get_unity_path(&io, path_str(&project)).await.unwrap(), None);

        // setting fields on an unregistered project reports no change
        assert!(
            !set_custom_unity_args(
                &io,
                path_str(&project),
                Some(vec!["-batchmode".to_string()])
            )
            .await
            .unwrap()
        );
        assert!(
            !set_unity_path(&io, path_str(&project), Some("/usr/bin/unity".to_string()))
                .await
                .unwrap()
        );
        assert!(
            !set_display_name(&io, path_str(&project), "Name".to_string())
                .await
                .unwrap()
        );
        assert!(!clear_display_name(&io, path_str(&project)).await.unwrap());
    }

    /// Opening a project compares the remembered path with installed editors
    /// verbatim. Forgetting it should let the user choose again.
    #[tokio::test]
    async fn unity_path_round_trips_and_forgets() {
        use crate::operations::projects::add_projects_from_paths;

        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let project = create_test_project(dir.path(), "Sample").await;
        add_projects_from_paths(&settings, &io, vec![path_str(&project)])
            .await
            .unwrap();
        let path = path_str(&project);

        // A freshly added project has no saved Unity path: the entry stays
        // hidden (the old `unityPath &&` visibility condition).
        assert_eq!(get_unity_path(&io, path.clone()).await.unwrap(), None);

        let editor = r"C:\Program Files\Unity\Hub\Editor\2022.3.22f1\Editor\Unity.exe";
        assert!(
            set_unity_path(&io, path.clone(), Some(editor.to_owned()))
                .await
                .unwrap()
        );
        assert_eq!(
            get_unity_path(&io, path.clone()).await.unwrap().as_deref(),
            Some(editor)
        );

        // Forgetting (the old mutation's `null`) clears the override: the
        // entry hides again.
        assert!(set_unity_path(&io, path.clone(), None).await.unwrap());
        assert_eq!(get_unity_path(&io, path).await.unwrap(), None);
    }
}
