/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Operations over the project collection: listing, adding, removing,
//! copying, favoriting, and project creation.
//!
//! The background "sync with real project" progress and per-project updates
//! are delivered through [`ProjectListListener`]; the Tauri GUI implements
//! it by emitting the `projects-update-in-progress` and `projects-updated`
//! events.

use super::load_project;
use crate::error::RustError;
use crate::state::{GuiConfigState, PackagesState, SettingsState, TemplatesState};
use crate::templates::{CreateProjectErr, ProjectTemplateInfo};
use crate::utils::{
    FileSystemTree, collect_notable_project_files_tree, create_dir_all_with_err,
    default_project_path, trash_delete,
};
use futures::future::{join_all, try_join_all};
use itertools::Itertools;
use log::{error, info};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use tokio::sync::Semaphore;
use vrc_get_vpm::ProjectType;
use vrc_get_vpm::UnityProject;
use vrc_get_vpm::environment::{
    InvalidRealProjectInformation, PackageInstaller, ProjectListMismatch, ProjectManagement,
    RealProjectInformation, UserProject, ValidRealProjectInformation, VccDatabaseConnection,
};
use vrc_get_vpm::io::{DefaultEnvironmentIo, DefaultProjectIo};
use vrc_get_vpm::version::UnityVersion;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriProject {
    // projet information
    name: String,
    path: String,
    project_type: TauriProjectType,
    unity: String,
    unity_revision: Option<String>,
    last_modified: i64,
    created_at: i64,
    display_name: Option<String>,
    favorite: bool,
    is_exists: bool,
    is_valid: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TauriUpdatedRealProjectInfo {
    // project information
    path: String,
    is_valid: bool,
    project_type: TauriProjectType,
    unity: String,
    unity_revision: Option<String>,
    display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TauriProjectType {
    Unknown,
    LegacySdk2,
    LegacyWorlds,
    LegacyAvatars,
    UpmWorlds,
    UpmAvatars,
    UpmStarter,
    Worlds,
    Avatars,
    VpmStarter,
}

impl From<ProjectType> for TauriProjectType {
    fn from(value: ProjectType) -> Self {
        match value {
            ProjectType::Unknown => Self::Unknown,
            ProjectType::LegacySdk2 => Self::LegacySdk2,
            ProjectType::LegacyWorlds => Self::LegacyWorlds,
            ProjectType::LegacyAvatars => Self::LegacyAvatars,
            ProjectType::UpmWorlds => Self::UpmWorlds,
            ProjectType::UpmAvatars => Self::UpmAvatars,
            ProjectType::UpmStarter => Self::UpmStarter,
            ProjectType::Worlds => Self::Worlds,
            ProjectType::Avatars => Self::Avatars,
            ProjectType::VpmStarter => Self::VpmStarter,
        }
    }
}

impl TauriProject {
    fn new(project: &UserProject) -> Self {
        let is_exists = std::fs::metadata(project.path())
            .map(|x| x.is_dir())
            .unwrap_or(false);
        Self {
            name: project.name().to_string(),
            path: project.path().to_string(),
            project_type: project.project_type().into(),
            unity: project
                .unity_version()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "unknown".into()),
            unity_revision: project.unity_revision().map(|x| x.to_string()),
            last_modified: project.last_modified().as_unix_milliseconds(),
            created_at: project.crated_at().as_unix_milliseconds(),
            display_name: project.display_name().map(|x| x.to_string()),
            favorite: project.favorite(),
            is_exists,
            is_valid: project.is_valid_project(),
        }
    }

    /// The project name (directory name or display name fallback).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The absolute path of the project directory.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The kind of the VPM project.
    pub fn project_type(&self) -> TauriProjectType {
        self.project_type.clone()
    }

    /// The Unity version string, or `unknown` when it could not be determined.
    pub fn unity(&self) -> &str {
        &self.unity
    }

    /// The project creation time in milliseconds since the Unix epoch.
    pub fn created_at(&self) -> i64 {
        self.created_at
    }

    /// The project last-modified time in milliseconds since the Unix epoch.
    pub fn last_modified(&self) -> i64 {
        self.last_modified
    }

    /// The Unity revision hash, when known.
    pub fn unity_revision(&self) -> Option<&str> {
        self.unity_revision.as_deref()
    }

    /// The user-assigned display name, when set.
    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }

    /// Whether the project is marked as favorite.
    pub fn favorite(&self) -> bool {
        self.favorite
    }

    /// Whether the project directory currently exists on the filesystem.
    pub fn is_exists(&self) -> bool {
        self.is_exists
    }

    /// Whether the project passes the validity checks of the project manager.
    pub fn is_valid(&self) -> bool {
        self.is_valid
    }
}

impl TauriUpdatedRealProjectInfo {
    fn new(project: &ValidRealProjectInformation) -> Self {
        Self {
            path: project.path().into(),
            is_valid: true,
            project_type: project.project_type().into(),
            unity: project.unity_version().to_string(),
            unity_revision: project.unity_revision().map(Into::into),
            display_name: project.display_name().map(Into::into),
        }
    }

    fn new_invalid(path: String) -> Self {
        Self {
            path,
            is_valid: false,
            project_type: TauriProjectType::Unknown,
            unity: String::new(),
            unity_revision: None,
            display_name: None,
        }
    }
}

/// Notifies the GUI about the background project-list sync.
///
/// The Tauri GUI implements this by emitting the `projects-update-in-progress`
/// and `projects-updated` events.
pub trait ProjectListListener: Send + Sync + 'static {
    /// Called with `true` when the background sync starts, `false` when it finishes.
    fn update_in_progress(&self, in_progress: bool);

    /// Called with the updated information of a single project.
    fn project_updated(&self, project: TauriUpdatedRealProjectInfo);
}

fn sync_with_real_project_background(
    projects: &[UserProject],
    io: &DefaultEnvironmentIo,
    listener: Arc<dyn ProjectListListener>,
) {
    static LAST_UPDATE: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    // update after one minutes.
    let mut lock = LAST_UPDATE.lock().unwrap_or_else(|mut e| {
        **e.get_mut() = None;
        e.into_inner()
    });
    if lock
        .map(|x| x.elapsed() > std::time::Duration::from_secs(60))
        .unwrap_or(true)
    {
        *lock = Some(Instant::now());
        // start update thread
        log::info!("starting sync with real project...");
        let io = io.clone();
        tokio::spawn(sync_with_real_project(
            projects.iter().map(|x| x.path().to_string()).collect(),
            io,
            listener,
        ));
    } else {
        log::info!("skipped sync with real project since last update was less than 1 minute ago");
    }

    async fn sync_with_real_project(
        projects: Vec<String>,
        io: DefaultEnvironmentIo,
        listener: Arc<dyn ProjectListListener>,
    ) {
        listener.update_in_progress(true);

        tokio::time::sleep(std::time::Duration::from_secs(1)).await;

        info!(
            "loading real project information of {} projects",
            projects.len()
        );

        let real_projects = join_all(projects.into_iter().map(async |project| {
            let real_project =
                match ValidRealProjectInformation::load_from_fs(&io, project.to_owned()).await {
                    Ok(Some(project)) => {
                        listener.project_updated(TauriUpdatedRealProjectInfo::new(&project));
                        RealProjectInformation::Valid(project)
                    }
                    Ok(None) => {
                        listener.project_updated(TauriUpdatedRealProjectInfo::new_invalid(
                            project.clone(),
                        ));
                        RealProjectInformation::Invalid(InvalidRealProjectInformation::new(project))
                    }
                    Err(err) => {
                        listener.project_updated(TauriUpdatedRealProjectInfo::new_invalid(
                            project.clone(),
                        ));
                        error!(gui_toast = false; "Error updating project information of {project}: {err}");
                        RealProjectInformation::Invalid(InvalidRealProjectInformation::new(project))
                    }
                };

            let _write = match crate::state::database_write(&io).await {
                Ok(write) => write,
                Err(e) => {
                    log::warn!("Skipped project metadata refresh: {e}");
                    return;
                }
            };
            let mut projects = match ProjectManagement::start_no_migration(&io).await {
                Ok(connection) => connection,
                Err(e) => {
                    error!("Error opening database: {e}");
                    return;
                }
            };
            match projects
                .sync_with_real_projects_information(real_project)
                .await
            {
                Ok(()) => {}
                Err(e) => {
                    error!("Error updating database: {e}");
                }
            }
        }))
        .await;
        listener.update_in_progress(false);

        info!(
            "updating database real project information of {} projects",
            real_projects.len()
        );

        info!("updated database based on real project information");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriProjects {
    projects: Vec<TauriProject>,
    only_in_vcc: Vec<TauriPartialProject>,
    only_in_vrc_get: Vec<TauriPartialProject>,
}

impl TauriProjects {
    /// The projects known to the project manager.
    pub fn projects(&self) -> &[TauriProject] {
        &self.projects
    }

    /// The projects that exist only in VCC's litedb — the mismatch
    /// dialog's "Only in VCC" side (ticket #012).
    pub fn only_in_vcc(&self) -> &[TauriPartialProject] {
        &self.only_in_vcc
    }

    /// The projects that exist only in vrc-get's sqlite database — the
    /// mismatch dialog's "Only in ALCOM" side (ticket #012).
    pub fn only_in_vrc_get(&self) -> &[TauriPartialProject] {
        &self.only_in_vrc_get
    }

    /// Flips the favorite flag of the project at `project_path` in-place.
    ///
    /// The projects screen's optimistic favorite toggle uses this to reflect
    /// the click immediately; when the backing [`set_favorite_project`] call
    /// fails the caller restores the previous flag with this same mutator.
    /// Returns whether a project with that path was found.
    pub fn set_favorite(&mut self, project_path: &str, favorite: bool) -> bool {
        match self
            .projects
            .iter_mut()
            .find(|project| project.path == project_path)
        {
            Some(project) => {
                project.favorite = favorite;
                true
            }
            None => false,
        }
    }

    /// Applies a background-sync update for one project in-place.
    ///
    /// The old GUI's `projects-updated` event patches the react-query cache
    /// the same way: find the project by path (a miss is a no-op), overwrite
    /// `is_valid`, and — only when the project is still valid — refresh the
    /// `unity`, `project_type`, `unity_revision`, and `display_name` fields.
    /// Returns whether a project with that path was found.
    pub fn update_real_project_info(&mut self, info: &TauriUpdatedRealProjectInfo) -> bool {
        let Some(project) = self
            .projects
            .iter_mut()
            .find(|project| project.path == info.path)
        else {
            return false;
        };
        project.is_valid = info.is_valid;
        if info.is_valid {
            project.unity = info.unity.clone();
            project.project_type = info.project_type.clone();
            project.unity_revision = info.unity_revision.clone();
            project.display_name = info.display_name.clone();
        }
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriPartialProject {
    path: String,
}

impl TauriPartialProject {
    /// The project's directory path.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Lists the projects known to the project manager, starting the background
/// sync with the real project information on the filesystem.
pub async fn get_projects(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    listener: Arc<dyn ProjectListListener>,
) -> Result<TauriProjects, RustError> {
    let edit = settings.project_edit(io).await?;
    let management = ProjectManagement::start(io).await?;
    drop(edit);

    info!("fetching projects");

    let projects = management.get_projects();

    sync_with_real_project_background(&projects, io, listener);

    let projects = projects.iter().map(TauriProject::new).collect::<Vec<_>>();
    let mut only_in_vcc = vec![];
    let mut only_in_vrc_get = vec![];

    for mismatch in management.find_project_list_mismatch().await? {
        match mismatch {
            ProjectListMismatch::OnlyInVcc { path } => {
                only_in_vcc.push(TauriPartialProject { path });
            }
            ProjectListMismatch::OnlyInVrcGet { path } => {
                only_in_vrc_get.push(TauriPartialProject { path });
            }
        }
    }

    Ok(TauriProjects {
        projects,
        only_in_vcc,
        only_in_vrc_get,
    })
}

/// Fixes the mismatch between the project lists of vcc.litedb and vrc-get's
/// sqlite database, as chosen by the user in the mismatch dialog.
pub async fn fix_project_list_mismatch(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    paths_to_restore_projects_from_litedb: &[String],
    paths_to_restore_projects_from_sqlite: &[String],
    paths_to_remove_projects_from_litedb: &[String],
    paths_to_remove_projects_from_sqlite: &[String],
) -> Result<(), RustError> {
    let edit = settings.project_edit(io).await?;
    let mut management = ProjectManagement::start(io).await?;
    management
        .fix_project_list_mismatch(
            &paths_to_restore_projects_from_litedb
                .iter()
                .map(|x| x.as_str())
                .collect::<Vec<_>>(),
            &paths_to_restore_projects_from_sqlite
                .iter()
                .map(|x| x.as_str())
                .collect::<Vec<_>>(),
            &paths_to_remove_projects_from_litedb
                .iter()
                .map(|x| x.as_str())
                .collect::<Vec<_>>(),
            &paths_to_remove_projects_from_sqlite
                .iter()
                .map(|x| x.as_str())
                .collect::<Vec<_>>(),
        )
        .await?;
    drop(edit);
    Ok(())
}

/// The outcome of adding the folders selected by the user as projects.
///
/// [`AddProjectsOutcome::InvalidSelection`] also covers folders that fail to
/// load as Unity projects; the GUI maps this to its picker result enum.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AddProjectsOutcome {
    InvalidSelection,
    AlreadyAdded,
    Successful,
}

/// Loads the Unity projects at `project_paths` and adds them to the project
/// manager. Folders that fail to load are reported as
/// [`AddProjectsOutcome::InvalidSelection`].
pub async fn add_projects_from_paths(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    project_paths: Vec<String>,
) -> Result<AddProjectsOutcome, RustError> {
    let unity_projects = match try_join_all(
        project_paths
            .into_iter()
            .map(|path| UnityProject::load(DefaultProjectIo::new(PathBuf::from(path).into()))),
    )
    .await
    {
        Ok(unity_projects) => unity_projects,
        Err(e) => {
            error!(gui_toast = false; "Error loading project: {e}");
            return Ok(AddProjectsOutcome::InvalidSelection);
        }
    };

    {
        let edit = settings.project_edit(io).await?;
        let mut projects = ProjectManagement::start(io).await?;

        if unity_projects.iter().any(|p| {
            projects
                .find_project(p.project_dir().to_str().unwrap())
                .is_ok_and(|x| x.is_some())
        }) {
            return Ok(AddProjectsOutcome::AlreadyAdded);
        }
        projects.add_projects(&unity_projects).await?;
        drop(edit);
    }

    Ok(AddProjectsOutcome::Successful)
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum TauriRemoveProjectResult {
    Successful,
    // Moving the project directory to the trash failed. The project is kept in the project list.
    DirectoryRemovalFailed { message: String },
}

/// Removes a project from the project list, optionally moving its directory
/// to the trash first. A project that disappears while the directory is being
/// trashed is treated as already removed.
pub async fn remove_project(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    project_path: &str,
    directory: bool,
) -> Result<TauriRemoveProjectResult, RustError> {
    if directory {
        let project = {
            let edit = settings.project_edit(io).await?;
            let projects = ProjectManagement::start(io).await?;
            let Some(project) = projects.find_project(project_path)? else {
                return Err(RustError::unrecoverable_str("project not found"));
            };
            drop(edit);
            project
        };

        let path = project.path();
        info!("removing project directory: {path}");

        if let Err(err) = trash_delete(PathBuf::from(path)).await {
            error!(gui_toast = false; "failed to remove project directory: {err}");
            return Ok(TauriRemoveProjectResult::DirectoryRemovalFailed {
                message: err.to_string(),
            });
        }
        info!("removed project directory: {path}");

        let edit = settings.project_edit(io).await?;
        let mut projects = ProjectManagement::start(io).await?;
        let Some(project) = projects.find_project(project_path)? else {
            // if project is removed while trashing, ignore
            return Ok(TauriRemoveProjectResult::Successful);
        };
        projects
            .remove_projects(std::slice::from_ref(&project))
            .await?;
        drop(edit);

        Ok(TauriRemoveProjectResult::Successful)
    } else {
        let edit = settings.project_edit(io).await?;
        let mut projects = ProjectManagement::start(io).await?;
        let Some(project) = projects.find_project(project_path)? else {
            return Err(RustError::unrecoverable_str("project not found"));
        };

        projects
            .remove_projects(std::slice::from_ref(&project))
            .await?;
        drop(edit);

        Ok(TauriRemoveProjectResult::Successful)
    }
}

#[derive(Serialize, Clone)]
pub struct TauriCopyProjectProgress {
    total: usize,
    proceed: usize,
    last_proceed: String,
}

impl TauriCopyProjectProgress {
    /// The total number of entries to copy.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The number of entries copied so far.
    pub fn proceed(&self) -> usize {
        self.proceed
    }

    /// The most recent progress line (the current entry's path).
    pub fn last_proceed(&self) -> &str {
        &self.last_proceed
    }
}

/// Possible destinations in the same order for preview and creation.
fn migration_folders(source: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    source
        .file_name()
        .and_then(|name| name.to_str())
        .into_iter()
        .flat_map(move |name| {
            (0..100).map(move |i| {
                if i == 0 {
                    source.with_file_name(format!("{name}-Migrated"))
                } else {
                    source.with_file_name(format!("{name}-Migrated-{i}"))
                }
            })
        })
}

/// Preview only. Copying still claims its destination atomically with create_dir.
pub async fn preview_migration_folder(source: &Path) -> Option<PathBuf> {
    for candidate in migration_folders(source) {
        if tokio::fs::symlink_metadata(&candidate)
            .await
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return Some(candidate);
        }
    }
    None
}

async fn create_migration_folder(source: &Path) -> io::Result<PathBuf> {
    for candidate in migration_folders(source) {
        match tokio::fs::create_dir(&candidate).await {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available migration folder name",
    ))
}

/// Copies the project at `source_path` to a new `-Migrated` folder and adds
/// the copy to the project list. Returns the new project path.
pub async fn copy_project_for_migration(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    source_path: &str,
    on_progress: impl Fn(TauriCopyProjectProgress) + Send,
) -> Result<String, RustError> {
    let new_path = create_migration_folder(Path::new(source_path)).await?;
    let new_path_str = new_path.into_os_string().into_string().unwrap();
    copy_project_engine(settings, io, source_path, &new_path_str, &on_progress).await
}

/// Copies the project at `source_path` to `new_path` and adds the copy to the
/// project list. Returns the new project path.
pub async fn copy_project(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    source_path: &str,
    new_path: &str,
    on_progress: impl Fn(TauriCopyProjectProgress) + Send,
) -> Result<String, RustError> {
    if let Ok(()) = tokio::fs::create_dir(&new_path).await {
        copy_project_engine(settings, io, source_path, new_path, &on_progress).await
    } else {
        Err(RustError::unrecoverable_str(
            "failed to create a new folder for migration",
        ))
    }
}

async fn copy_project_engine<F>(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    source_path: &str,
    new_path: &str,
    on_progress: &F,
) -> Result<String, RustError>
where
    F: Fn(TauriCopyProjectProgress) + Send,
{
    let source_dir = Path::new(source_path);
    let new_dir = Path::new(new_path);

    info!("copying project for migration: {source_path} -> {new_path}");

    let file_tree =
        collect_notable_project_files_tree(PathBuf::from(source_dir), false, false).await?;
    let total_files = file_tree.count_all();

    info!("collecting files for copy finished, total files: {total_files}");

    struct CopyFileContext<'a, F> {
        proceed: AtomicUsize,
        total_files: usize,
        new_path: &'a Path,
        semaphore: Semaphore,
        on_progress: &'a F,
    }

    impl<'a, F> CopyFileContext<'a, F>
    where
        F: Fn(TauriCopyProjectProgress) + Send,
    {
        fn on_finish(&self, entry: &FileSystemTree) {
            let proceed = self
                .proceed
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let last_proceed = entry.relative_path().to_string();

            (self.on_progress)(TauriCopyProjectProgress {
                total: self.total_files,
                proceed: proceed + 1,
                last_proceed,
            });
        }

        async fn process(&self, entry: &FileSystemTree) -> io::Result<()> {
            let new_entry = self.new_path.join(entry.relative_path());

            if entry.is_dir() {
                let permission = self.semaphore.acquire().await.unwrap();
                if let Err(e) = tokio::fs::create_dir(&new_entry).await
                    && e.kind() != io::ErrorKind::AlreadyExists
                {
                    return Err(e);
                }
                drop(permission);

                try_join_all(entry.iter().map(|x| self.process(x))).await?;
            } else {
                let permission = self.semaphore.acquire().await.unwrap();
                tokio::fs::copy(entry.absolute_path(), new_entry).await?;
                drop(permission);

                self.on_finish(entry);
            }

            Ok(())
        }
    }

    let parallelism = std::thread::available_parallelism()
        .map(|x| x.get() * 2)
        .unwrap_or(4);

    info!("Copying project with parallelism: {parallelism}");

    CopyFileContext {
        proceed: AtomicUsize::new(0),
        total_files,
        new_path: new_dir,
        semaphore: Semaphore::new(parallelism),
        on_progress,
    }
    .process(&file_tree)
    .await?;

    info!("copied project for migration. adding to project list");

    let unity_project = load_project(new_path.to_string()).await?;

    let edit = settings.project_edit(io).await?;
    let mut projects = ProjectManagement::start(io).await?;
    projects
        .add_projects(std::slice::from_ref(&unity_project))
        .await?;
    drop(edit);

    Ok(new_path.to_string())
}

/// Sets (or clears) the favorite flag of a project in the project list.
pub async fn set_favorite_project(
    io: &DefaultEnvironmentIo,
    project_path: &str,
    favorite: bool,
) -> Result<(), RustError> {
    let _write = crate::state::database_write(io).await?;
    let mut projects = ProjectManagement::start_no_migration(io).await?;
    if !projects.set_favorite(project_path, favorite).await? {
        return Err(RustError::unrecoverable_str("project not found"));
    };
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TauriProjectTemplateInfo {
    pub display_name: String,
    pub id: String,
    pub unity_versions: Vec<String>,
    pub update_date: Option<String>,
    pub has_unitypackage: bool,
    pub source_path: Option<String>,
    pub available: bool,
}

impl From<&ProjectTemplateInfo> for TauriProjectTemplateInfo {
    fn from(info: &ProjectTemplateInfo) -> Self {
        Self {
            display_name: info.display_name.clone(),
            id: info.id.clone(),
            unity_versions: info
                .unity_versions
                .iter()
                .sorted_by_key(|&&x| Reverse(x))
                .map(|x| x.to_string())
                .unique()
                .collect(),
            update_date: info.update_date.map(|x| x.to_string()),
            has_unitypackage: info
                .alcom_template
                .as_ref()
                .map(|x| !x.unity_packages.is_empty())
                .unwrap_or(false),
            source_path: info
                .source_path
                .as_ref()
                .map(|x| x.to_string_lossy().into_owned()),
            available: info.available,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TauriProjectCreationInformation {
    templates: Vec<TauriProjectTemplateInfo>,
    recent_project_locations: Vec<String>,
    favorite_templates: Vec<String>,
    last_used_template: Option<String>,
    templates_version: u32,
    default_path: String,
}

impl TauriProjectCreationInformation {
    /// The template list in the backend's order.
    pub fn templates(&self) -> &[TauriProjectTemplateInfo] {
        &self.templates
    }

    /// The favorited template ids, in favorite order.
    pub fn favorite_templates(&self) -> &[String] {
        &self.favorite_templates
    }

    /// Mutable access to the favorited template ids: the packages screen
    /// toggles favorites and rolls the list back when the persist fails.
    pub fn favorite_templates_mut(&mut self) -> &mut Vec<String> {
        &mut self.favorite_templates
    }

    /// The recent project locations, most recent last (the config's order).
    pub fn recent_project_locations(&self) -> &[String] {
        &self.recent_project_locations
    }

    /// The last used template's id, when there was one.
    pub fn last_used_template(&self) -> Option<&str> {
        self.last_used_template.as_deref()
    }

    /// The template list's version: `create_project` re-reads the template
    /// store with it, so the information and the creation share a store.
    pub fn templates_version(&self) -> u32 {
        self.templates_version
    }

    /// The default project location the creation dialog starts with.
    pub fn default_path(&self) -> &str {
        &self.default_path
    }
}

/// Loads the template list and the project-creation defaults (recent
/// locations, favorites, default path) for the project-creation dialog.
pub async fn get_project_creation_information(
    settings: &SettingsState,
    templates: &TemplatesState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
) -> Result<TauriProjectCreationInformation, RustError> {
    let unity_paths = {
        let connection = VccDatabaseConnection::connect(io).await?;

        connection
            .get_unity_installations()
            .iter()
            .filter_map(|unity| unity.version())
            .collect::<Vec<_>>()
    };

    let recent_project_locations = config.get().recent_project_locations.clone();
    let last_used_template = config.get().last_used_template.clone();
    let favorite_templates = config.get().favorite_templates.clone();

    let templates =
        templates.save(crate::templates::load_resolve_all_templates(io, &unity_paths).await?);

    let mut settings = settings.load_mut(io).await?;
    let default_path = default_project_path(&mut settings).to_string();
    settings.maybe_save().await?;

    Ok(TauriProjectCreationInformation {
        templates: templates.iter().map(Into::into).collect(),
        recent_project_locations,
        templates_version: templates.version(),
        default_path,
        last_used_template,
        favorite_templates,
    })
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum TauriCreateProjectResult {
    Successful,
    MissingUnityPackages { paths: Vec<String> },
}

/// Creates a project from a template, records the location in the GUI config,
/// and resolves/installs the template's packages into the new project.
#[allow(clippy::too_many_arguments)]
pub async fn create_project(
    packages: &PackagesState,
    settings: &SettingsState,
    config: &GuiConfigState,
    templates: &TemplatesState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    base_path: &str,
    project_name: &str,
    template_id: &str,
    template_version: u32,
    unity_version: &str,
) -> Result<TauriCreateProjectResult, RustError> {
    let templates = templates
        .get_versioned(template_version)
        .ok_or_else(|| RustError::unrecoverable_str("Templates info version mismatch (bug)"))?;

    let unity_version = UnityVersion::parse(unity_version)
        .ok_or_else(|| RustError::unrecoverable_str("Bad Unity Version (unparsable)"))?;

    let base_path = Path::new(base_path);
    let base_path = {
        if !base_path.has_root() {
            let mut components = base_path.components().collect::<Vec<_>>();

            match (components.first(), components.get(1)) {
                (Some(Component::Prefix(_)), Some(Component::RootDir)) => {
                    // starts with 'C:/', good!
                }
                (Some(Component::Prefix(prefix)), _) => {
                    if matches!(prefix.kind(), Prefix::Disk(_)) {
                        // starts with 'C:yourpath', we should insert / after prefix
                        components.insert(1, Component::RootDir);
                    } else {
                        // starts with '\\?\', no problem
                    }
                }
                (Some(Component::RootDir), _) => {
                    // starts with '/', good!
                }
                (Some(_), _) => {
                    // starts with 'yourpath', insert '/'
                    components.insert(0, Component::RootDir);
                }
                _ => {}
            }

            components.iter().collect()
        } else {
            base_path.to_path_buf()
        }
    };
    let path = base_path.join(project_name);

    // update recent locations and last template
    {
        let mut config = config.load_mut().await?;
        let base_path_str = base_path.as_os_str().to_str().unwrap();
        if let Some(path_index) = config
            .recent_project_locations
            .iter()
            .position(|x| x == base_path_str)
        {
            let base_path = config.recent_project_locations.remove(path_index);
            config.recent_project_locations.push(base_path);
        } else {
            let to_remove = config.recent_project_locations.len().saturating_sub(8 - 1);
            config.recent_project_locations.drain(0..to_remove);
            config
                .recent_project_locations
                .push(base_path_str.to_string());
        }
        config.last_used_template = Some(template_id.to_string());
        config.save().await?;
    }

    // we split creating folder into two phases
    // because we want to fail if the project folder already exists.

    // create parent directory if not exists (unlikely to happen)
    create_dir_all_with_err(&base_path).await?;

    // create project directory
    match tokio::fs::create_dir(&path).await {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(RustError::unrecoverable_str(format!(
                "project folder already exists: {}",
                path.display()
            )));
        }
        Err(e) => {
            return Err(e.into());
        }
    }

    let mut unity_project = match crate::templates::create_project(
        io,
        &templates,
        template_id,
        &path,
        project_name,
        unity_version,
    )
    .await
    {
        Ok(unity_project) => unity_project,
        Err(e) => {
            // remove_dir only succeeds if nothing has been written yet
            tokio::fs::remove_dir(&path).await.ok();
            return match e {
                CreateProjectErr::MissingUnityPackages(paths) => {
                    let paths: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
                    error!(gui_toast = false; "unitypackage files not found: {}", paths.join(", "));
                    Ok(TauriCreateProjectResult::MissingUnityPackages { paths })
                }
                e => Err(RustError::unrecoverable(e)),
            };
        }
    };

    let packages = packages.load_fully(settings, io, http, config).await?;

    // add the project to listing
    let edit = settings.project_edit(io).await?;
    let mut projects = ProjectManagement::start(io).await?;
    projects
        .add_projects(std::slice::from_ref(&unity_project))
        .await?;
    drop(edit);

    {
        let installer = PackageInstaller::new(io, Some(http));

        // finally, resolve the project folder
        let request = unity_project.resolve_request(packages.collection()).await?;
        unity_project
            .apply_pending_changes(&installer, request)
            .await?;
    }
    Ok(TauriCreateProjectResult::Successful)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::test_util::{create_test_project, path_str, temp_env};
    use std::sync::Mutex;

    struct NoopListener;
    impl ProjectListListener for NoopListener {
        fn update_in_progress(&self, _in_progress: bool) {}
        fn project_updated(&self, _project: TauriUpdatedRealProjectInfo) {}
    }

    fn noop_listener() -> Arc<dyn ProjectListListener> {
        Arc::new(NoopListener)
    }

    #[tokio::test]
    async fn refreshing_the_project_list_does_not_undo_another_sessions_settings() {
        let (dir, io) = temp_env();
        let project = create_test_project(dir.path(), "Sample").await;
        let library = SettingsState::new();
        let preferences = SettingsState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        add_projects_from_paths(&library, &io, vec![path_str(&project)])
            .await
            .unwrap();
        let (refresh, change) = tokio::join!(
            get_projects(&library, &io, noop_listener()),
            crate::operations::settings::set_show_prerelease_packages(&io, &preferences, true),
        );
        refresh.unwrap();
        change.unwrap();
        let reopened = SettingsState::new();
        let projects = get_projects(&reopened, &io, noop_listener()).await.unwrap();
        assert_eq!(projects.projects()[0].path(), path_str(&project));
        let saved = crate::operations::settings::get_settings(&reopened, &config, &io)
            .await
            .unwrap();
        assert!(saved.show_prerelease_packages);
    }

    #[tokio::test]
    async fn adds_projects_and_lists_them_with_the_screen_fields() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let project_path = create_test_project(dir.path(), "Sample").await;

        let outcome = add_projects_from_paths(&settings, &io, vec![path_str(&project_path)])
            .await
            .unwrap();
        assert_eq!(outcome, AddProjectsOutcome::Successful);

        let projects = get_projects(&settings, &io, noop_listener()).await.unwrap();
        assert_eq!(projects.projects.len(), 1);
        let project = &projects.projects[0];
        assert_eq!(project.path, path_str(&project_path));
        assert_eq!(project.unity, "2022.3.6f1");
        assert_eq!(project.unity_revision.as_deref(), Some("b9e6e7e9fa2d"));
        assert!(project.is_exists);
        assert!(project.is_valid);
        assert!(!project.favorite);
        assert!(projects.only_in_vcc.is_empty());
        assert!(projects.only_in_vrc_get.is_empty());
    }

    #[tokio::test]
    async fn adding_the_same_project_twice_reports_already_added() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let project = create_test_project(dir.path(), "Sample").await;

        add_projects_from_paths(&settings, &io, vec![path_str(&project)])
            .await
            .unwrap();
        let outcome = add_projects_from_paths(&settings, &io, vec![path_str(&project)])
            .await
            .unwrap();
        assert_eq!(outcome, AddProjectsOutcome::AlreadyAdded);
    }

    #[tokio::test]
    async fn adding_a_folder_that_is_not_a_unity_project_is_invalid_selection() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let not_a_project = dir.path().join("NotAProject");
        std::fs::create_dir(&not_a_project).unwrap();

        let outcome = add_projects_from_paths(&settings, &io, vec![path_str(&not_a_project)])
            .await
            .unwrap();
        assert_eq!(outcome, AddProjectsOutcome::InvalidSelection);
    }

    #[tokio::test]
    async fn removes_projects_from_the_list() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let project = create_test_project(dir.path(), "Sample").await;

        add_projects_from_paths(&settings, &io, vec![path_str(&project)])
            .await
            .unwrap();
        let result = remove_project(&settings, &io, &path_str(&project), false)
            .await
            .unwrap();
        assert!(matches!(result, TauriRemoveProjectResult::Successful));

        let projects = get_projects(&settings, &io, noop_listener()).await.unwrap();
        assert!(projects.projects.is_empty());
        // the directory itself is kept when directory removal is not requested
        assert!(project.exists());
    }

    #[tokio::test]
    async fn removing_an_unknown_project_is_an_error() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();

        let err = remove_project(&settings, &io, "/nonexistent/project", false)
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "project not found"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn copies_project_files_and_registers_the_copy() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let source = create_test_project(dir.path(), "Sample").await;
        std::fs::create_dir(source.join("Assets")).unwrap();
        std::fs::write(source.join("Assets/hello.txt"), "hello").unwrap();

        let new_path = dir.path().join("Copy");
        let progresses = Mutex::new(Vec::new());
        let result = copy_project(
            &settings,
            &io,
            &path_str(&source),
            &path_str(&new_path),
            |progress| progresses.lock().unwrap().push(progress),
        )
        .await
        .unwrap();

        assert_eq!(result, path_str(&new_path));
        assert!(new_path.join("Assets/hello.txt").exists());
        assert!(new_path.join("Packages/vpm-manifest.json").exists());
        assert!(new_path.join("ProjectSettings/ProjectVersion.txt").exists());

        let progresses = progresses.into_inner().unwrap();
        assert!(!progresses.is_empty());
        // existing progress semantics: `total` counts every tree node
        // (3 directories + 3 files here) while one event is emitted per file
        assert_eq!(progresses.last().unwrap().total, 6);
        assert_eq!(
            progresses.iter().map(|x| x.proceed).max(),
            Some(3),
            "progress must count every copied file"
        );

        let projects = get_projects(&settings, &io, noop_listener()).await.unwrap();
        assert_eq!(projects.projects.len(), 1);
        assert!(
            projects
                .projects
                .iter()
                .any(|x| x.path == path_str(&new_path))
        );
    }

    #[tokio::test]
    async fn copy_for_migration_creates_a_migrated_sibling() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let source = create_test_project(dir.path(), "Sample").await;

        let result = copy_project_for_migration(&settings, &io, &path_str(&source), |_| {})
            .await
            .unwrap();

        assert_eq!(result, path_str(&dir.path().join("Sample-Migrated")));
        assert!(
            Path::new(&result)
                .join("ProjectSettings/ProjectVersion.txt")
                .exists()
        );
    }

    #[tokio::test]
    async fn favorite_flag_toggles_and_unknown_projects_error() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let project = create_test_project(dir.path(), "Sample").await;

        add_projects_from_paths(&settings, &io, vec![path_str(&project)])
            .await
            .unwrap();
        set_favorite_project(&io, &path_str(&project), true)
            .await
            .unwrap();

        let projects = get_projects(&settings, &io, noop_listener()).await.unwrap();
        assert!(projects.projects[0].favorite);

        let err = set_favorite_project(&io, "/nonexistent/project", true)
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "project not found"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn project_creation_information_reports_config_and_settings_defaults() {
        let (_dir, io) = temp_env();
        let settings = SettingsState::new();
        let templates = TemplatesState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        let info = get_project_creation_information(&settings, &templates, &config, &io)
            .await
            .unwrap();

        // the builtin templates are always present; no user templates exist yet
        let template_ids = info
            .templates
            .iter()
            .map(|x| x.id.as_str())
            .collect::<Vec<_>>();
        assert!(template_ids.contains(&"com.anatawa12.vrc-get.vrchat.avatars"));
        assert!(template_ids.contains(&"com.anatawa12.vrc-get.vrchat.worlds"));
        assert!(template_ids.contains(&"com.anatawa12.vrc-get.blank"));
        assert_eq!(info.templates.len(), 3);
        assert!(!info.default_path.is_empty());
        assert!(info.recent_project_locations.is_empty());
        assert!(info.favorite_templates.is_empty());
        assert!(info.last_used_template.is_none());
    }

    #[tokio::test]
    async fn create_project_rejects_stale_template_versions_and_bad_unity_versions() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let templates = TemplatesState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let packages = PackagesState::new();
        let http = reqwest::Client::new();
        let version = templates.save(Vec::new()).version();

        let err = create_project(
            &packages,
            &settings,
            &config,
            &templates,
            &io,
            &http,
            &path_str(dir.path()),
            "Project",
            "template-id",
            version + 1,
            "2022.3.6f1",
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "Templates info version mismatch (bug)"),
            "unexpected error: {err:?}"
        );

        let err = create_project(
            &packages,
            &settings,
            &config,
            &templates,
            &io,
            &http,
            &path_str(dir.path()),
            "Project",
            "template-id",
            version,
            "not-a-unity-version",
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "Bad Unity Version (unparsable)"),
            "unexpected error: {err:?}"
        );
    }

    /// The mismatch dialog's data contract (ticket #012): the screen types
    /// deserialize from the `environmentProjects` payload shape the old UI's
    /// fixtures carry, and the accessors expose both mismatch sides.
    #[test]
    fn mismatch_payloads_deserialize_and_expose_both_sides() {
        let payload = serde_json::json!({
            "projects": [],
            "only_in_vcc": [{ "path": "/home/tester/Projects/VccOnlyWorld" }],
            "only_in_vrc_get": [{ "path": "/home/tester/Projects/GetOnlyWorld" }],
        });
        let projects: TauriProjects = serde_json::from_value(payload).unwrap();
        assert!(projects.projects().is_empty());
        assert_eq!(
            projects.only_in_vcc()[0].path(),
            "/home/tester/Projects/VccOnlyWorld"
        );
        assert_eq!(
            projects.only_in_vrc_get()[0].path(),
            "/home/tester/Projects/GetOnlyWorld"
        );
    }

    /// The background-sync patch (ticket #013): the `projects-updated`
    /// event's in-place rules — a path miss changes nothing, `is_valid`
    /// always applies, and the information fields apply only to a
    /// still-valid project.
    #[test]
    fn real_project_info_patches_in_place() {
        let payload = serde_json::json!({
            "projects": [{
                "name": "World",
                "path": "/home/tester/Projects/World",
                "project_type": "UpmWorlds",
                "unity": "2022.3.6f1",
                "unity_revision": "b9e6e7e9fa2d",
                "last_modified": 100,
                "created_at": 90,
                "display_name": null,
                "favorite": false,
                "is_exists": true,
                "is_valid": true
            }],
            "only_in_vcc": [],
            "only_in_vrc_get": []
        });
        let mut projects: TauriProjects = serde_json::from_value(payload).unwrap();

        // A path miss changes nothing.
        let miss = TauriUpdatedRealProjectInfo {
            path: "/somewhere/else".to_string(),
            is_valid: false,
            project_type: TauriProjectType::Unknown,
            unity: String::new(),
            unity_revision: None,
            display_name: None,
        };
        assert!(!projects.update_real_project_info(&miss));
        assert!(projects.projects()[0].is_valid());

        // The invalidation applies on its own; the invalid payload's empty
        // information fields do not overwrite the project's.
        let invalid = TauriUpdatedRealProjectInfo {
            path: "/home/tester/Projects/World".to_string(),
            is_valid: false,
            project_type: TauriProjectType::Unknown,
            unity: String::new(),
            unity_revision: None,
            display_name: None,
        };
        assert!(projects.update_real_project_info(&invalid));
        assert!(!projects.projects()[0].is_valid());
        assert_eq!(projects.projects()[0].unity(), "2022.3.6f1");

        // A valid update refreshes the information fields.
        let valid = TauriUpdatedRealProjectInfo {
            path: "/home/tester/Projects/World".to_string(),
            is_valid: true,
            project_type: TauriProjectType::LegacyWorlds,
            unity: "2019.4.31f1".to_string(),
            unity_revision: Some("aaaa".to_string()),
            display_name: Some("My World".to_string()),
        };
        assert!(projects.update_real_project_info(&valid));
        let patched = &projects.projects()[0];
        assert!(patched.is_valid());
        assert_eq!(patched.unity(), "2019.4.31f1");
        assert_eq!(patched.unity_revision(), Some("aaaa"));
        assert_eq!(patched.display_name(), Some("My World"));
    }
}
