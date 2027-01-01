/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The operations over the application state, shared between the GUIs.
//!
//! Every operation takes the state caches ([`crate::state`]) and the
//! environment io as plain arguments and returns UI-neutral results;
//! progress and background events flow through listener/callback seams
//! instead of GUI-framework emits. The `#[tauri::command]` functions in
//! `vrc-get-gui` are thin adapters over these functions and must preserve
//! the command signatures, event names, and error serde shapes the
//! frontend consumes.

pub mod packages;
pub mod project;
pub mod projects;
pub mod settings;
pub mod templates;

use crate::error::RustError;
use std::path::{Path, PathBuf};
use vrc_get_vpm::UnityProject;
use vrc_get_vpm::environment::{ProjectManagement, ProjectManagementError};
use vrc_get_vpm::io::{DefaultEnvironmentIo, DefaultProjectIo};

/// The default Unity launch arguments, shared with the frontend.
///
/// Note: remember to change similar in typescript.
pub static DEFAULT_UNITY_ARGUMENTS: &[&str] = &[];

/// Loads the Unity project at `project_path` from the filesystem.
pub async fn load_project(project_path: String) -> Result<UnityProject, RustError> {
    Ok(UnityProject::load(DefaultProjectIo::new(PathBuf::from(project_path).into())).await?)
}

/// Records that the project was modified recently, logging (never failing) on error.
pub async fn update_project_last_modified(io: &DefaultEnvironmentIo, project_dir: &Path) {
    async fn inner(
        io: &DefaultEnvironmentIo,
        project_dir: &Path,
    ) -> Result<(), ProjectManagementError> {
        let _write = crate::state::database_write(io)
            .await
            .map_err(ProjectManagementError::LoadLitedb)?;
        let mut projects = ProjectManagement::start_no_migration(io).await?;
        projects
            .update_project_last_modified(&project_dir.to_string_lossy())
            .await?;
        Ok(())
    }

    if let Err(err) = inner(io, project_dir).await {
        log::error!("error updating project updated_at on vcc: {err}");
    }
}

#[cfg(test)]
pub(crate) mod test_util {
    use std::path::{Path, PathBuf};

    use tempfile::TempDir;
    use vrc_get_vpm::io::DefaultEnvironmentIo;

    /// Creates a temporary environment rooted at a fresh temp directory.
    ///
    /// The [`TempDir`] must outlive the [`DefaultEnvironmentIo`]; keep both.
    pub fn temp_env() -> (TempDir, DefaultEnvironmentIo) {
        let dir = tempfile::tempdir().unwrap();
        let io = DefaultEnvironmentIo::new(dir.path().to_path_buf().into_boxed_path());
        (dir, io)
    }

    /// Creates a minimal Unity project loadable by `UnityProject::load` at
    /// `<root>/<name>`, and returns the project directory.
    pub async fn create_test_project(root: &Path, name: &str) -> PathBuf {
        let path = root.join(name);
        tokio::fs::create_dir_all(path.join("Packages"))
            .await
            .unwrap();
        tokio::fs::write(
            path.join("Packages/vpm-manifest.json"),
            r#"{"dependencies":{},"locked":{}}"#,
        )
        .await
        .unwrap();
        tokio::fs::create_dir_all(path.join("ProjectSettings"))
            .await
            .unwrap();
        tokio::fs::write(
            path.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.6f1\n\
             m_EditorVersionWithRevision: 2022.3.6f1 (b9e6e7e9fa2d)\n",
        )
        .await
        .unwrap();
        path
    }

    /// Returns the path as an owned `String` for test comparisons.
    pub fn path_str(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }
}
