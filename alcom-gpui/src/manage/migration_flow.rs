/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The Unity-version migration flow's runtime (ticket #015): the port of the
//! old UI's `unityVersionChange` (vrc-get-gui/app/_main/projects/manage/
//! -unity-migration.tsx). The old flow is one long async function of
//! sequential dialogs and commands; GPUI has no per-call channels, so the
//! same lifecycle is modelled as a [`MigrationFlow`] state machine whose
//! async steps ride the shared [`crate::background`] plumbing (the same
//! progress + cancellation semantics as the package-change flow) and whose
//! dialogs the manage screen renders.
//!
//! The decision logic — the change-kind detection, the Unity search, the
//! backup-type choices, the VRC-migration guard, the Unity launch arguments
//! and the finalize toast — lives in [`super::migration`] (the contracts,
//! committed first per the ticket). This module drives them.

use std::{process::Stdio, sync::Arc};

use tokio::sync::mpsc::UnboundedSender;

use alcom_core::error::RustError;
use alcom_core::unity_dependency::MissingUnityDependency;
use alcom_core::unity_output::read_unity_output_lines;

use crate::background::TaskEvent;
use crate::projects::unity::unity_start_options;

use super::migration::{
    ChangeUnityData, FindUnityForChange, MigrationFinalizeOutcome, MigrationOutputBuffer,
    ProjectBackupType, migration_unity_args,
};

use super::standalone::BackupProgress;

/// Where the migration flow is. Mirrors the old `unityVersionChange`'s
/// sequence of dialogs and commands; each variant is either a dialog awaiting
/// the user or an async step whose events the screen drains.
#[derive(Debug)]
pub enum MigrationPhase {
    /// `NoExactUnity2022Dialog`: the target (or its China alternative) is not
    /// installed. Offers the Unity Hub install link (when the target is a
    /// recommended version) and a re-check.
    UnityNotFound {
        /// The Unity Hub install link, when the target is recommended.
        install_link: Option<String>,
        /// A re-check is running (the old `recheck.isPending`: the button
        /// disables and shows its spinner).
        rechecking: bool,
        /// The last re-check found nothing (the old `notFound`: the warning
        /// below the description).
        not_found: bool,
    },
    /// The backup-type confirmation (`MigrationConfirmMigrationPatchDialog`,
    /// `MigrationConfirmMigrationDialog` or `UnityVersionChange`, per
    /// [`super::migration::confirm_dialog_kind`]).
    ConfirmBackup {
        /// Which of the three confirmation dialogs to render.
        dialog_kind: super::migration::ConfirmDialogKind,
    },
    /// `UnitySelectorDialog`: several Unity installations match, so the user
    /// picks one. `(path, version, from_hub)` per installation.
    SelectUnity {
        /// The matching installations.
        installations: Vec<(String, String, bool)>,
    },
    /// `confirmUnityDependencies` is running — in batch mode (the old
    /// `{ batchMode: true }` in `-unity-migration.tsx`), since the
    /// migration runs Unity with `-batchmode`. A missing dependency
    /// transitions to [`MigrationPhase::DependencyDialog`]; a clean check
    /// (or one that errored, which the core treats as nothing missing)
    /// advances the flow.
    ConfirmDeps {
        /// The dependency check's event queue; the settled value is the
        /// check's missing dependency.
        queue: Vec<TaskEvent<String, Option<MissingUnityDependency>>>,
    },
    /// The check found a missing dependency: the fix-up dialog
    /// ([`crate::projects::dialogs::ProjectDialog::UnityDependency`]) is
    /// open at the projects-view level and the flow waits behind it —
    /// continue advances the migration, cancel drops it.
    DependencyDialog,
    /// `MigrationCopyingDialog`: the project is being copied to its
    /// `-Migrated` folder before the migration.
    Copying {
        /// The copy's event queue (archive progress snapshots + the new
        /// project path).
        queue: Vec<TaskEvent<BackupProgress, String>>,
        /// The dialog's progress state — the old dialog's `useState`
        /// progress, adopted by the old rule.
        progress: BackupProgress,
    },
    /// `BackupProjectDialog`: the project is being backed up to an archive
    /// before the migration.
    BackingUp {
        /// The backup's event queue (archive progress snapshots + the
        /// archive path).
        queue: Vec<TaskEvent<BackupProgress, String>>,
        /// The dialog's progress state — the old dialog's `useState`
        /// progress, adopted by the old rule.
        progress: BackupProgress,
    },
    /// `projectMigrateVrcUnity` is running (the VRChat SDK migration step
    /// before launching Unity), when [`super::migration::vrc_migration_target`]
    /// is `Some`.
    Migrating {
        /// The VRC migration's event queue.
        queue: Vec<TaskEvent<String, ()>>,
    },
    /// `MigrationCallingUnityForMigrationDialog`: Unity is running in
    /// batch mode for the migration, its output streaming line by line.
    CallingUnity {
        /// The retained output lines (the old dialog's 201-line buffer).
        output: MigrationOutputBuffer,
        /// The Unity invocation's event queue (output lines + the outcome).
        queue: Vec<TaskEvent<String, MigrationFinalizeOutcome>>,
    },
}

/// The running Unity-version migration. The fields are the old
/// `unityVersionChange`'s locals, kept across the flow's resumable steps.
pub struct MigrationFlow {
    /// A retry can target exactly the same project, editor and phase.
    pub(super) attempt: Arc<()>,
    /// The Unity version the migration targets.
    pub target_version: String,
    /// Whether the Unity search may fall back to the China variant.
    pub may_use_china_variant: bool,
    /// The detected change kind (the old `data`).
    pub data: ChangeUnityData,
    /// The project's original path.
    pub project_path: String,
    /// The available folder shown before copying. The copy operation claims
    /// its own destination in case another process takes the previewed name.
    pub copy_preview: Option<String>,
    /// The path the migration runs against: the original for an in-place
    /// migration, the `-Migrated` copy's path after a copy.
    pub migrate_project_path: String,
    /// The Unity search's result.
    pub found: FindUnityForChange,
    /// The backup choice the user made (set in [`MigrationPhase::ConfirmBackup`]).
    pub backup_type: Option<ProjectBackupType>,
    /// The Unity installation the migration launches (set in
    /// [`MigrationPhase::SelectUnity`] or taken from a single match).
    pub unity_path: Option<String>,
    /// The chosen Unity installation's version.
    pub unity_version: Option<String>,
    /// Where the flow is.
    pub phase: MigrationPhase,
    /// The running async step's tracked operation; [`TrackedOperation::cancel`]
    /// aborts it (the old GUI's cancel handle). `None` while a dialog awaits
    /// the user.
    pub operation: Option<crate::background::TrackedOperation>,
}

impl MigrationFlow {
    /// Dropping the worker cannot roll back a copy or SDK migration, or
    /// stop a Unity process that is already importing the project.
    pub(crate) fn can_cancel(&self) -> bool {
        !matches!(
            self.phase,
            MigrationPhase::Copying { .. }
                | MigrationPhase::Migrating { .. }
                | MigrationPhase::CallingUnity { .. }
        )
    }

    /// Builds the flow from the seam's request, running the old
    /// `unityVersionChange`'s first steps synchronously: the change-kind
    /// detection and the Unity search (both pure, on the loaded versions).
    /// The caller checks `is_unity_running` and raises the
    /// "close unity before migration" toast before constructing this.
    pub fn new(
        target_version: String,
        current_version: String,
        may_use_china_variant: bool,
        is_vrc: bool,
        unity_versions: &alcom_core::operations::settings::TauriUnityVersions,
        project_path: String,
    ) -> Self {
        let data =
            super::migration::detect_change_unity_kind(&current_version, &target_version, is_vrc);
        let found = super::migration::find_unity_for_unity_change(
            unity_versions,
            &target_version,
            may_use_china_variant,
        );
        // The in-place path until a copy replaces it (the old
        // `migrateProjectPath`).
        let migrate_project_path = project_path.clone();
        let phase = match &found {
            FindUnityForChange::NotFound { install_link } => MigrationPhase::UnityNotFound {
                install_link: install_link.clone(),
                rechecking: false,
                not_found: false,
            },
            FindUnityForChange::Found { .. } => MigrationPhase::ConfirmBackup {
                dialog_kind: super::migration::confirm_dialog_kind(&data),
            },
        };
        Self {
            attempt: Arc::new(()),
            target_version,
            may_use_china_variant,
            data,
            project_path,
            copy_preview: None,
            migrate_project_path,
            found,
            backup_type: None,
            unity_path: None,
            unity_version: None,
            phase,
            operation: None,
        }
    }
}

/// Launches Unity for the migration — the old `project_call_unity_for_migration`
/// (vrc-get-gui/src/commands/project.rs). Unity runs with the migration
/// arguments ([`migration_unity_args`], in the old order), the configured
/// start environment ([`unity_start_options`]), and its stdout/stderr piped;
/// every output line is emitted as a [`TaskEvent::Progress`] on `tx` (the old
/// `send_lines` → `{channel}:progress`), trimmed like the old emit. When the
/// process exits, the outcome is [`MigrationFinalizeOutcome`].
pub async fn call_unity_for_migration(
    config: &alcom_core::config::GuiConfig,
    project_path: &str,
    unity_path: &str,
    tx: &UnboundedSender<TaskEvent<String, MigrationFinalizeOutcome>>,
) -> Result<MigrationFinalizeOutcome, RustError> {
    let unity_project = alcom_core::operations::load_project(project_path.to_string()).await?;
    let start_options = unity_start_options(config).await;

    let project_dir = unity_project.project_dir();
    let project_dir = project_dir
        .to_str()
        .ok_or_else(|| RustError::unrecoverable_str("the project directory is not valid UTF-8"))?;
    let args = migration_unity_args(project_dir);

    let mut command = tokio::process::Command::new(unity_path);
    alcom_core::os::apply_start_options(command.as_std_mut(), &start_options);
    let mut child = command
        .args(args.iter().map(|arg| arg.as_str()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()?;

    // Stream both pipes line by line, exactly as the old `send_lines` did:
    // each trimmed line is a progress event. The readers are awaited after
    // the process exits so every line lands before the `Finished` event.
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(tokio::spawn(async move {
            read_unity_output_lines(stdout, |line| {
                let _ = tx.send(TaskEvent::Progress(line.trim().to_string()));
            })
            .await;
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(tokio::spawn(async move {
            read_unity_output_lines(stderr, |line| {
                let _ = tx.send(TaskEvent::Progress(line.trim().to_string()));
            })
            .await;
        }));
    }

    let status = child.wait().await?;
    for reader in readers {
        let _ = reader.await;
    }

    Ok(if status.success() {
        MigrationFinalizeOutcome::FinishedSuccessfully
    } else {
        MigrationFinalizeOutcome::ExistsWithNonZero {
            status: status.to_string(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcom_core::operations::settings::TauriUnityVersions;
    use alcom_core::state::GuiConfigState;
    use std::path::Path;
    use tokio::sync::mpsc::unbounded_channel;
    use vrc_get_vpm::io::DefaultEnvironmentIo;

    fn unity_versions(paths: Vec<(String, String, bool)>, recommended: &str) -> TauriUnityVersions {
        TauriUnityVersions {
            unity_paths: paths,
            recommended_version: recommended.to_string(),
            install_recommended_version_link: "https://unitsthunk/2022".to_string(),
            recommended_6000_0_version: "6000.0.38f1".to_string(),
            install_recommended_6000_0_version_link: "https://unitsthunk/6000".to_string(),
        }
    }

    /// A target that is installed opens the backup-type confirmation.
    #[test]
    fn flow_starts_at_confirm_backup_when_the_target_is_found() {
        let versions = unity_versions(
            vec![(
                "/opt/unity/2022".to_string(),
                "2022.3.62f1".to_string(),
                false,
            )],
            "2022.3.62f1",
        );
        let flow = MigrationFlow::new(
            "2022.3.62f1".to_string(),
            "2021.3.45f1".to_string(),
            true,
            true,
            &versions,
            "/proj".to_string(),
        );
        assert!(matches!(flow.phase, MigrationPhase::ConfirmBackup { .. }));
        // The in-place path until a copy replaces it.
        assert_eq!(flow.migrate_project_path, "/proj");
    }

    /// A missing target that matches a recommended version opens the
    /// not-found dialog carrying that version's install link.
    #[test]
    fn flow_starts_at_unity_not_found_with_the_install_link() {
        let versions = unity_versions(Vec::new(), "2022.3.62f1");
        let flow = MigrationFlow::new(
            "2022.3.62f1".to_string(),
            "2021.3.45f1".to_string(),
            true,
            true,
            &versions,
            "/proj".to_string(),
        );
        match flow.phase {
            MigrationPhase::UnityNotFound { install_link, .. } => {
                assert_eq!(install_link.as_deref(), Some("https://unitsthunk/2022"));
            }
            _ => panic!("expected UnityNotFound"),
        }
    }

    /// A minimal project `load_project` reads (mirrors alcom-core's
    /// `create_test_project`).
    fn fixture_project(dir: &Path) {
        std::fs::create_dir_all(dir.join("Packages")).unwrap();
        std::fs::write(
            dir.join("Packages/vpm-manifest.json"),
            r#"{"dependencies":{},"locked":{}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("ProjectSettings")).unwrap();
        std::fs::write(
            dir.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.6f1\nm_EditorVersionWithRevision: 2022.3.6f1 (b9e6e7e9fa2d)\n",
        )
        .unwrap();
    }

    /// A fake Unity executable: records its argv, prints one line each to
    /// stdout and stderr, and exits with `code`.
    fn fake_unity(dir: &Path, code: i32) -> std::path::PathBuf {
        #[cfg(windows)]
        let (name, script) = (
            "fake-unity.cmd",
            format!(
                "@echo off\r\n\
                 >\"%~dp0args.txt\" echo %*\r\n\
                 echo unity-stdout-line\r\n\
                 >&2 echo unity-stderr-line\r\n\
                 exit /b {code}\r\n"
            ),
        );
        #[cfg(unix)]
        let (name, script) = (
            "fake-unity",
            format!(
                "#!/bin/sh\n\
                 echo \"$@\" > \"${{0%/*}}/args.txt\"\n\
                 echo unity-stdout-line\n\
                 echo unity-stderr-line >&2\n\
                 exit {code}\n"
            ),
        );
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    /// Runs `call_unity_for_migration` against the fake Unity, returning the
    /// streamed progress lines, the recorded argv and the finalize outcome.
    async fn run_call_unity(code: i32) -> (Vec<String>, String, MigrationFinalizeOutcome) {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("MyProject");
        fixture_project(&project);
        let script = fake_unity(temp.path(), code);
        let args_file = temp.path().join("args.txt");

        let io = DefaultEnvironmentIo::new(temp.path().to_path_buf().into_boxed_path());
        let config_state = GuiConfigState::new_load(&io).await.unwrap();
        let config = config_state.get();

        let (tx, mut rx) = unbounded_channel();
        let outcome = call_unity_for_migration(
            &config,
            project.to_str().unwrap(),
            script.to_str().unwrap(),
            &tx,
        )
        .await
        .unwrap();

        // The readers are awaited before the call returns, so every line has
        // landed on the channel.
        let mut lines = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let TaskEvent::Progress(line) = event {
                lines.push(line);
            }
        }
        let args = std::fs::read_to_string(&args_file).unwrap();
        (lines, args, outcome)
    }

    /// AC: Unity is invoked with the migration arguments in the old order,
    /// its output streams line by line, and a zero exit is a success.
    #[tokio::test]
    async fn call_unity_streams_output_and_succeeds_on_zero_exit() {
        let (lines, args, outcome) = run_call_unity(0).await;
        assert!(matches!(
            outcome,
            MigrationFinalizeOutcome::FinishedSuccessfully
        ));
        // Both piped streams are emitted as trimmed progress lines.
        assert!(
            lines.contains(&"unity-stdout-line".to_string()),
            "lines: {lines:?}"
        );
        assert!(
            lines.contains(&"unity-stderr-line".to_string()),
            "lines: {lines:?}"
        );
        // cmd.exe preserves the quotes around arguments in %*.
        #[cfg(windows)]
        let args = args.replace('"', "");
        assert!(
            args.starts_with("-quit -batchmode -ignorecompilererrors -logFile - -projectPath "),
            "args: {args}"
        );
        assert!(args.contains("MyProject"), "args: {args}");
    }

    /// AC: a non-zero Unity exit maps to `ExistsWithNonZero` (the error
    /// toast the finalize switch raises).
    #[tokio::test]
    async fn call_unity_maps_nonzero_exit_to_exists_with_nonzero() {
        let (_, _, outcome) = run_call_unity(3).await;
        match outcome {
            MigrationFinalizeOutcome::ExistsWithNonZero { status } => {
                assert!(status.contains('3'), "status: {status}");
            }
            other => panic!("expected ExistsWithNonZero, got {other:?}"),
        }
    }
}
