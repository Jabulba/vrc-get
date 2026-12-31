/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The standalone manage-menu flows (ticket #026): the copy-project and
//! backup-project menu entries of the manage screen's project menu.
//!
//! The old UI's sources are:
//! - `vrc-get-gui/app/_main/projects/manage/index.tsx` — the menu's
//!   `onCopyProject` / `onBackup` handlers (no fresh fetch and no
//!   launching re-check: both entries hand the screen's `projectPath`
//!   straight to the dialog);
//! - `vrc-get-gui/app/_main/projects/manage/-copy-project.tsx` — the
//!   copy flow (`copyProject`): the name dialog + the copying dialog;
//! - `vrc-get-gui/components/BackupProjectDialog.tsx` — the backup
//!   dialog: progress + cancel, the canceled/succeeded toasts.
//!
//! The copy flow reuses the projects list's copy dialog verbatim
//! ([`crate::projects::dialogs::CopyDialogState`] — the same dialog the
//! old UI's standalone entry opens); the only manage-specific piece is
//! the post-success navigation (the old `copyProject`'s optional
//! `navigate` argument), which lives on [`crate::projects_view::ProjectsView`].
//!
//! This module carries the backup dialog's state machine — the
//! [`BackupProgress`] snapshot with the old adoption rule, the
//! [`StandaloneBackup`] flow state and its drain — riding the shared
//! [`crate::background`] plumbing exactly like the migration flow's
//! backup sub-step ([`super::view`]'s `spawn_backup`), and
//! [`run_standalone_backup`], the production future shape (the same
//! [`super::backup::create_backup`] the migration sub-step calls, with
//! the progress mapped onto the dialog's snapshot).
//!
//! Neither standalone entry re-checks Unity's running state or refetches
//! project data before proceeding — unlike the migration flow — so the
//! flows touch no cached query data (the #025 handoff's cached-data gap
//! does not reach them; evidence: `index.tsx`'s `onCopyProject` /
//! `onBackup` call the dialogs directly).

use alcom_core::error::RustError;
use alcom_core::state::{GuiConfigState, SettingsState};
use tokio::sync::mpsc::UnboundedSender;
use vrc_get_vpm::io::DefaultEnvironmentIo;

use crate::background::TaskEvent;
use crate::widgets::toast::ToastKind;

// ---------------------------------------------------------------------------
// The backup dialog's progress snapshot
// ---------------------------------------------------------------------------

/// The backup dialog's progress snapshot — the old
/// `BackupProjectDialog`'s `TauriCreateBackupProgress` state
/// (`{proceed, total, last_proceed}`), mapped from the compressor's
/// progress events.
#[derive(Clone, Debug)]
pub struct BackupProgress {
    /// Files (entries) backed up so far.
    pub proceed: usize,
    /// The total entry count.
    pub total: usize,
    /// The most recent progress line (the compressor's current entry,
    /// "Collecting files", "finalizing...").
    pub last_proceed: String,
}

impl BackupProgress {
    /// The old dialog's initial `useState` state
    /// (`{proceed: 0, total: 1, last_proceed: ""}`).
    pub fn initial() -> Self {
        Self {
            proceed: 0,
            total: 1,
            last_proceed: String::new(),
        }
    }

    /// The old `setProgress` adoption rule: a snapshot behind the current
    /// one never lands; an equal-or-ahead snapshot replaces it (the last
    /// line updates even at an unchanged `proceed`).
    pub fn adopt(&mut self, next: Self) {
        // The old `if (prev.proceed > progress.proceed) return prev`: a
        // behind snapshot never lands; an equal-or-ahead one replaces.
        if self.proceed <= next.proceed {
            *self = next;
        }
    }

    /// The dialog's last-proceed line: the snapshot's text, or the old
    /// UI's hardcoded fallback while it is empty.
    pub fn last_proceed_line(&self, lang: crate::i18n::Language) -> &str {
        if self.last_proceed.is_empty() {
            // The old `progress.last_proceed || "Collecting files…"` —
            // the fallback is hardcoded in the old UI; no locale defines
            // a key for it, so this port hardcodes it too.
            lang.ui("packages.collecting_files")
        } else {
            &self.last_proceed
        }
    }
}

/// The standalone backup's completion — the old `BackupProjectDialog`'s
/// promise outcomes for the standalone entry (no header): the old
/// `callAsyncCommand` promise resolves `"cancelled"` on the cancel event,
/// the archive path on success, and rejects through `dialog.error` on
/// failure.
pub enum StandaloneBackupOutcome {
    /// The user canceled; the old promise resolved `"cancelled"`.
    Cancelled,
    /// The archive was created; its path.
    Succeeded(String),
    /// The command failed; the view raises the thrown-error toast (the
    /// old `dialog.error` rejection).
    Failed(RustError),
}

/// The completion toast for the non-error outcomes — the old dialog's
/// `!header` branch: `(kind, key, name)`. A canceled backup toasts
/// normally with no placeholder; a created one toasts successfully with
/// the archive's file name (`nameFromPath`). `Failed` has no plain toast
/// (the view raises `push_thrown_error`), so it maps to `None`.
pub fn backup_completion_toast(
    outcome: &StandaloneBackupOutcome,
) -> Option<(ToastKind, &'static str, Option<String>)> {
    match outcome {
        StandaloneBackupOutcome::Cancelled => {
            Some((ToastKind::Normal, "projects:toast:backup canceled", None))
        }
        StandaloneBackupOutcome::Succeeded(archive_path) => Some((
            ToastKind::Success,
            "projects:toast:backup succeeded with name",
            Some(crate::projects::dialogs::name_from_path(archive_path)),
        )),
        StandaloneBackupOutcome::Failed(_) => None,
    }
}

/// The same copy step and file progress for editor upgrades and SDK migration.
pub async fn run_migration_copy(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    source: &str,
    tx: UnboundedSender<TaskEvent<BackupProgress, String>>,
) -> Result<String, RustError> {
    alcom_core::operations::projects::copy_project_for_migration(settings, io, source, move |p| {
        let _ = tx.send(TaskEvent::Progress(BackupProgress {
            proceed: p.proceed(),
            total: p.total(),
            last_proceed: p.last_proceed().to_owned(),
        }));
    })
    .await
}

/// Runs the standalone backup — the production future shape: the same
/// [`super::backup::create_backup`] the migration's backup sub-step
/// calls, with each [`alcom_core::compressor::TauriCreateBackupProgress`]
/// mapped onto the dialog's [`BackupProgress`] snapshot and announced on
/// `tx` (the old `{channel}:progress` events).
pub async fn run_standalone_backup(
    settings: &SettingsState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
    project_path: &str,
    tx: &UnboundedSender<TaskEvent<BackupProgress, String>>,
) -> Result<String, RustError> {
    // The closure must be `'static` (create_backup's bound): own a
    // sender clone, like the migration sub-step's `tx_progress`.
    let tx = tx.clone();
    super::backup::create_backup(settings, config, io, project_path, move |progress| {
        let _ = tx.send(TaskEvent::Progress(BackupProgress {
            proceed: progress.proceed(),
            total: progress.total(),
            last_proceed: progress.last_proceed().to_string(),
        }));
    })
    .await
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tokio::sync::mpsc::unbounded_channel;

    /// The old dialog's initial `useState` state: zero progress, a
    /// denominator of 1, an empty last line.
    #[test]
    fn backup_progress_initial_matches_the_old_dialog_state() {
        let initial = BackupProgress::initial();
        assert_eq!(initial.proceed, 0);
        assert_eq!(initial.total, 1);
        assert_eq!(initial.last_proceed, "");
    }

    /// The old `setProgress` rule (`if (prev.proceed > progress.proceed)
    /// return prev`): a behind snapshot never lands; an equal-or-ahead
    /// one replaces it — the last line updates even at an unchanged
    /// `proceed` (the compressor's "finalizing..." after the last file).
    #[test]
    fn backup_progress_adoption_keeps_the_newest_snapshot() {
        let mut progress = BackupProgress::initial();

        // The first real event: total grows, proceed stays 0.
        progress.adopt(BackupProgress {
            proceed: 0,
            total: 42,
            last_proceed: "Collecting files".to_string(),
        });
        assert_eq!(progress.total, 42);
        assert_eq!(progress.last_proceed, "Collecting files");

        // A behind snapshot (a lagging wake) never lands.
        progress.adopt(BackupProgress {
            proceed: 3,
            total: 42,
            last_proceed: "Assets/scene.txt".to_string(),
        });
        progress.adopt(BackupProgress {
            proceed: 2,
            total: 42,
            last_proceed: "stale".to_string(),
        });
        assert_eq!(progress.proceed, 3);
        assert_eq!(progress.last_proceed, "Assets/scene.txt");

        // An equal proceed still replaces the snapshot (the line moves).
        progress.adopt(BackupProgress {
            proceed: 3,
            total: 42,
            last_proceed: "finalizing...".to_string(),
        });
        assert_eq!(progress.last_proceed, "finalizing...");
    }

    /// The dialog renders `progress.last_proceed || "Collecting
    /// files..."` — the fallback is the old UI's hardcoded string (no
    /// i18n key exists for it in any locale).
    #[test]
    fn backup_progress_last_line_falls_back_while_empty() {
        let mut progress = BackupProgress::initial();
        assert_eq!(
            progress.last_proceed_line(crate::i18n::Language::En),
            "Collecting files…"
        );
        progress.last_proceed = "Assets/scene.txt".to_string();
        assert_eq!(
            progress.last_proceed_line(crate::i18n::Language::En),
            "Assets/scene.txt"
        );
    }

    /// The completion toast mapping — the old dialog's `!header` branch:
    /// a canceled backup toasts normally with no placeholder, a created
    /// backup toasts successfully with the archive's file name; a
    /// failure has no plain toast (the view raises the thrown-error
    /// toast).
    #[test]
    fn backup_completion_toast_mapping() {
        let canceled = backup_completion_toast(&StandaloneBackupOutcome::Cancelled).unwrap();
        assert_eq!(canceled.0, ToastKind::Normal);
        assert_eq!(canceled.1, "projects:toast:backup canceled");
        assert_eq!(canceled.2, None);

        let succeeded = backup_completion_toast(&StandaloneBackupOutcome::Succeeded(
            "/home/u/ALCOM/Backups/MyProject-2026-12-16T10-00-00.zip".to_string(),
        ))
        .unwrap();
        assert_eq!(succeeded.0, ToastKind::Success);
        assert_eq!(succeeded.1, "projects:toast:backup succeeded with name");
        assert_eq!(
            succeeded.2.as_deref(),
            Some("MyProject-2026-12-16T10-00-00.zip"),
            "the toast names the archive's file name (the old nameFromPath)"
        );

        assert!(
            backup_completion_toast(&StandaloneBackupOutcome::Failed(
                alcom_core::error::RustError::Unrecoverable {
                    message: "boom".to_string()
                },
            ))
            .is_none(),
            "a failure routes to the thrown-error toast, not a plain one"
        );
    }

    /// Artifact identity (the #015 approach): the standalone backup's
    /// production future produces the same archive the old UI's command
    /// produces — the project's notable files, byte-identical — and
    /// streams the full progress triple (proceed/total/last line).
    #[tokio::test]
    async fn standalone_backup_archive_matches_the_old_command_artifact() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        std::fs::create_dir_all(project.join("Assets")).unwrap();
        std::fs::write(project.join("Assets/scene.txt"), b"scene contents\n").unwrap();
        std::fs::create_dir_all(project.join("Packages")).unwrap();
        std::fs::write(
            project.join("Packages/manifest.json"),
            b"{\"dependencies\":{}}\n",
        )
        .unwrap();
        std::fs::create_dir_all(project.join("ProjectSettings")).unwrap();
        std::fs::write(
            project.join("ProjectSettings/ProjectVersion.txt"),
            b"m_EditorVersion: 2022.3.62f1\n",
        )
        .unwrap();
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

        let (tx, mut rx) = unbounded_channel();
        let backup_path =
            run_standalone_backup(&settings, &config, &io, project.to_str().unwrap(), &tx)
                .await
                .unwrap();

        // The archive lives in the configured backup directory, named
        // {project}-{timestamp}.zip (the old command's naming).
        let path = std::path::Path::new(&backup_path);
        assert_eq!(path.parent().unwrap(), backup_dir.as_path());
        let file_name = path.file_name().unwrap().to_str().unwrap();
        assert!(
            file_name.starts_with("MyProject-") && file_name.ends_with(".zip"),
            "unexpected backup name: {file_name}"
        );

        // The archive's content is byte-identical to the project's
        // notable files — the same artifact the old UI's backup produces.
        let entries = read_zip(path).await;
        assert_eq!(
            entries.get("Assets/scene.txt").map(|e| e.content.clone()),
            Some(b"scene contents\n".to_vec())
        );
        assert_eq!(
            entries
                .get("Packages/manifest.json")
                .map(|e| e.content.clone()),
            Some(b"{\"dependencies\":{}}\n".to_vec())
        );
        assert_eq!(
            entries
                .get("ProjectSettings/ProjectVersion.txt")
                .map(|e| e.content.clone()),
            Some(b"m_EditorVersion: 2022.3.62f1\n".to_vec())
        );

        // The progress stream carries the full triple: the compressor's
        // initial "Collecting files" event, per-entry lines and the
        // final "finalizing..." line.
        let mut snapshots = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let TaskEvent::Progress(snapshot) = event {
                snapshots.push(snapshot);
            }
        }
        assert!(!snapshots.is_empty(), "no progress events streamed");
        assert!(
            snapshots
                .iter()
                .any(|s| s.last_proceed == "Collecting files"),
            "snapshots: {snapshots:?}"
        );
        assert!(
            snapshots
                .iter()
                .any(|s| s.last_proceed.contains("scene.txt")),
            "snapshots: {snapshots:?}"
        );
        assert!(
            snapshots.iter().any(|s| s.last_proceed == "finalizing..."),
            "snapshots: {snapshots:?}"
        );
        assert!(
            snapshots
                .iter()
                .any(|s| s.proceed == s.total && s.total > 0),
            "snapshots: {snapshots:?}"
        );
    }

    /// Reads a zip archive into entry name → content: the shared
    /// test-support reader in [`crate::manage::backup`] (the #015
    /// content-comparison approach), mapped onto this module's entries.
    async fn read_zip(path: &Path) -> std::collections::BTreeMap<String, ZipEntry> {
        crate::manage::backup::read_zip(path)
            .await
            .into_iter()
            .map(|(name, (content, _compression))| (name, ZipEntry { content }))
            .collect()
    }

    struct ZipEntry {
        content: Vec<u8>,
    }
}
