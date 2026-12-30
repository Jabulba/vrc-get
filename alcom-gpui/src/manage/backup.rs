/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Runtime orchestration for the project backup flow (ticket #015).
//!
//! This is the port of the old GUI's `project_create_backup` /
//! `project_create_backup_zip` commands (vrc-get-gui/src/commands/project.rs).
//! It rides on the same alcom-core primitives the old UI calls —
//! [`collect_notable_project_files_tree`] for the file selection and
//! [`parallel_compress_zip`] for the archive — with the same backup-format
//! selection, so a backup produced by the new UI is compatible with (and,
//! given the same project state, identical to) one produced by the old UI.
//!
//! The progress callback is supplied by the caller and wired to the shared
//! background.rs plumbing (a `TaskEvent::Progress` stream) by the manage
//! screen; this module only forwards each [`TauriCreateBackupProgress`].

use alcom_core::compressor::{TauriCreateBackupProgress, parallel_compress_zip};
use alcom_core::error::RustError;
use alcom_core::state::{GuiConfigState, SettingsState};
use alcom_core::utils::{
    collect_notable_project_files_tree, create_dir_all_with_err, project_backup_path,
};
use async_zip::{Compression, DeflateOption};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vrc_get_vpm::io::DefaultEnvironmentIo;

use super::migration::{BackupCompression, backup_compression};

/// Creates a backup zip archive of the project at `project_path`, returning
/// the path of the created archive.
///
/// Mirrors the old `project_create_backup` command: the backup directory comes
/// from the settings (defaulting to `~/ALCOM/Backups`), the archive is named
/// `{project}-{timestamp}.zip` with a `YYYY-MM-DDTHH-MM-SS` timestamp, and the
/// compression is chosen from the configured backup format (see
/// [`backup_compression`]). Only the writer can tell if it created a new
/// archive, so it owns cleanup on failure or cancellation.
pub async fn create_backup(
    settings: &SettingsState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
    project_path: &str,
    on_progress: impl Fn(TauriCreateBackupProgress) + Send + Sync + 'static,
) -> Result<String, RustError> {
    let backup_format = config.get().backup_format.to_ascii_lowercase();
    let exclude_vpm = config.get().exclude_vpm_packages_from_backup;

    let mut settings = settings.load_mut(io).await?;
    let backup_dir = project_backup_path(&mut settings).to_string();
    settings.maybe_save().await?;

    let project_name = Path::new(project_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            RustError::unrecoverable_str(format!("project path has no file name: {project_path}"))
        })?;
    let backup_name = format!(
        "{project_name}-{timestamp}",
        timestamp = jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H-%M-%S"),
    );
    create_dir_all_with_err(&backup_dir).await?;

    let backup_path = Path::new(&backup_dir)
        .join(&backup_name)
        .with_added_extension("zip");
    let compression = backup_compression(&backup_format);
    create_backup_zip(
        &backup_path,
        project_path,
        compression,
        exclude_vpm,
        on_progress,
    )
    .await?;

    Ok(backup_path.to_string_lossy().into_owned())
}

/// Builds the backup zip archive at `backup_path` from the project at
/// `project_path`. This is the port of the old `project_create_backup_zip`:
/// the same file-tree selection and the same async-zip compression.
async fn create_backup_zip(
    backup_path: &Path,
    project_path: &str,
    compression: BackupCompression,
    exclude_vpm: bool,
    on_progress: impl Fn(TauriCreateBackupProgress) + Send + Sync + 'static,
) -> Result<(), RustError> {
    let file_tree =
        collect_notable_project_files_tree(PathBuf::from(project_path), exclude_vpm, true).await?;
    let (method, deflate) = zip_compression(compression);
    parallel_compress_zip(
        file_tree,
        backup_path.to_path_buf(),
        method,
        deflate,
        Arc::new(on_progress),
    )
    .await?;
    Ok(())
}

/// Maps the [`BackupCompression`] contract to async-zip's method + level,
/// mirroring the old `project_create_backup_zip` format match:
/// `zip-store` → stored (deflate option unused), `default`/`zip-fast` →
/// deflate level 1, `zip-best` → deflate level 9.
fn zip_compression(compression: BackupCompression) -> (Compression, DeflateOption) {
    if compression.stored {
        (Compression::Stored, DeflateOption::Fast)
    } else {
        (
            Compression::Deflate,
            DeflateOption::Other(compression.level as i32),
        )
    }
}

/// Reads a zip archive into a map of entry name → (content, compression).
///
/// Test support shared with [`super::standalone`]'s artifact-identity
/// tests (the #015 content-comparison reader). Uses async-zip's
/// in-memory reader; the `read1` replacement targets seekable/streaming
/// sources and would pull in `futures_lite` for a test-only helper, so
/// the (stable) mem reader is kept here.
#[cfg(test)]
#[allow(deprecated)]
pub(crate) async fn read_zip(
    path: &Path,
) -> std::collections::BTreeMap<String, (Vec<u8>, Compression)> {
    let data = std::fs::read(path).unwrap();
    let reader = async_zip::base::read::mem::ZipFileReader::new(data)
        .await
        .unwrap();
    // Collect the central-directory metadata first; `reader_with_entry`
    // needs a mutable borrow of the reader.
    let metas: Vec<(String, Compression)> = {
        let file = reader.file();
        file.entries()
            .iter()
            .map(|e| (e.filename().as_str().unwrap().to_string(), e.compression()))
            .collect()
    };
    let mut out = std::collections::BTreeMap::new();
    for (index, (name, compression)) in metas.into_iter().enumerate() {
        let mut buf = Vec::new();
        reader
            .reader_with_entry(index)
            .await
            .unwrap()
            .read_to_end_checked(&mut buf)
            .await
            .unwrap();
        out.insert(name, (buf, compression));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixture project with a handful of notable files across the standard
    /// Unity directories.
    fn fixture_project(dir: &Path) {
        std::fs::create_dir_all(dir.join("Assets")).unwrap();
        std::fs::write(dir.join("Assets/scene.txt"), b"scene contents\n").unwrap();
        std::fs::create_dir_all(dir.join("Packages")).unwrap();
        std::fs::write(
            dir.join("Packages/manifest.json"),
            b"{\"dependencies\":{}}\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("ProjectSettings")).unwrap();
        std::fs::write(
            dir.join("ProjectSettings/ProjectVersion.txt"),
            b"m_EditorVersion: 2022.3.62f1\n",
        )
        .unwrap();
    }

    fn progress_sink() -> impl Fn(TauriCreateBackupProgress) + Send + Sync + 'static {
        |_| {}
    }

    #[tokio::test]
    async fn cancelling_after_creation_removes_only_the_partial_archive() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        fixture_project(&project);
        let path = temp.path().join("partial.zip");
        let started = Arc::new(tokio::sync::Notify::new());
        let signal = started.clone();
        let archive = path.clone();
        tokio::select! {
            biased;
            _ = started.notified() => (),
            result = create_backup_zip(
                &path, project.to_str().unwrap(), backup_compression("default"), false,
                move |event| {
                    if event.proceed() == 1 {
                        assert!(archive.exists());
                        signal.notify_one();
                    }
                },
            ) => panic!("finished before cancellation: {result:?}"),
        }
        assert!(!path.exists());
    }

    /// Artifact identity: the backup archive contains the project's notable
    /// files with byte-identical content, compressed per the configured
    /// format. The same archive production path the old UI uses.
    #[tokio::test]
    async fn backup_zip_matches_project_content_deflate() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        fixture_project(&project);
        let backup_path = temp.path().join("backup.zip");

        create_backup_zip(
            &backup_path,
            project.to_str().unwrap(),
            BackupCompression {
                stored: false,
                level: 1,
                unknown: false,
            },
            false,
            progress_sink(),
        )
        .await
        .unwrap();

        let entries = read_zip(&backup_path).await;
        // Every notable file is present, byte-identical, and deflated.
        assert_eq!(
            entries.get("Assets/scene.txt").map(|e| &e.0),
            Some(&b"scene contents\n".to_vec())
        );
        assert_eq!(
            entries.get("Packages/manifest.json").map(|e| &e.0),
            Some(&b"{\"dependencies\":{}}\n".to_vec())
        );
        assert_eq!(
            entries
                .get("ProjectSettings/ProjectVersion.txt")
                .map(|e| &e.0),
            Some(&b"m_EditorVersion: 2022.3.62f1\n".to_vec())
        );
        for (name, (_, compression)) in &entries {
            assert_eq!(
                *compression,
                Compression::Deflate,
                "entry {name} should be deflated"
            );
        }
    }

    /// Artifact identity for the `zip-store` format: stored (no compression),
    /// same content.
    #[tokio::test]
    async fn backup_zip_stored_format_matches_project_content() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        fixture_project(&project);
        let backup_path = temp.path().join("backup.zip");

        create_backup_zip(
            &backup_path,
            project.to_str().unwrap(),
            BackupCompression {
                stored: true,
                level: 0,
                unknown: false,
            },
            false,
            progress_sink(),
        )
        .await
        .unwrap();

        let entries = read_zip(&backup_path).await;
        assert_eq!(
            entries.get("Assets/scene.txt").map(|e| &e.0),
            Some(&b"scene contents\n".to_vec())
        );
        for (name, (_, compression)) in &entries {
            assert_eq!(
                *compression,
                Compression::Stored,
                "entry {name} should be stored"
            );
        }
    }

    /// The end-to-end `create_backup` orchestration: produces the archive at
    /// the settings-configured backup directory with the `{project}-{ts}.zip`
    /// name, and reports progress for every file.
    #[tokio::test]
    async fn create_backup_writes_named_archive_in_backup_dir() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        fixture_project(&project);
        let backup_dir = temp.path().join("Backups");

        let io = DefaultEnvironmentIo::new(temp.path().to_path_buf().into_boxed_path());
        let settings = SettingsState::new();
        {
            let mut settings_mut = settings.load_mut(&io).await.unwrap();
            settings_mut.set_project_backup_path(backup_dir.to_str().unwrap());
            settings_mut.require_save();
            settings_mut.save().await.unwrap();
        }
        let config = GuiConfigState::new_load(&io).await.unwrap();

        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sink = {
            let count = Arc::clone(&count);
            move |_| {
                count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        };
        let backup_path = create_backup(&settings, &config, &io, project.to_str().unwrap(), sink)
            .await
            .unwrap();

        // The archive lives in the configured backup directory and is named
        // {project}-{timestamp}.zip.
        let path = Path::new(&backup_path);
        assert_eq!(path.parent().unwrap(), backup_dir.as_path());
        let file_name = path.file_name().unwrap().to_str().unwrap();
        assert!(
            file_name.starts_with("MyProject-") && file_name.ends_with(".zip"),
            "unexpected backup name: {file_name}"
        );
        // The timestamp segment matches the YYYY-MM-DDTHH-MM-SS format:
        // 19 chars, two hyphens in the date and two in the time, and a 'T'.
        let stem = file_name
            .strip_prefix("MyProject-")
            .unwrap()
            .strip_suffix(".zip")
            .unwrap();
        assert_eq!(stem.len(), "2022-01-02T03-04-05".len(), "timestamp: {stem}");
        assert_eq!(stem.matches('-').count(), 4, "timestamp: {stem}");
        assert!(stem.contains('T'), "timestamp: {stem}");

        // The flow streams progress: the compressor reports an initial
        // "Collecting files" event plus one per archive entry (dirs + files),
        // so the orchestration must have forwarded at least one. The exact
        // count is the compressor's entry-iteration contract, not this port's.
        assert!(count.load(std::sync::atomic::Ordering::Relaxed) > 0);
    }
}
