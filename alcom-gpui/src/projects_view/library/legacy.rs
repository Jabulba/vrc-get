// SPDX-License-Identifier: MPL-2.0

//! Convert an SDK3 world or avatar to VPM. Unlike an editor upgrade this never
//! runs Unity, and Manage must open the actual destination returned by the copy.

use super::*;
use crate::background::TrackedOperation;
use crate::manage::migration::ProjectBackupType;
use alcom_core::operations::{
    project::migrate_project_to_vpm_with_packages, projects::preview_migration_folder,
};

pub(crate) struct LegacyMigration {
    pub(super) project: TauriProject,
    pub(super) choice: ProjectBackupType,
    pub(super) phase: Phase,
    // Dropping the dialog also drops its receiver. A canceled archive must
    // never start conversion, even if its completion is already queued.
    task: gpui::Task<()>,
}

pub(super) enum Phase {
    Review {
        copy: Option<String>,
        backup_dir: Option<String>,
    },
    Preparing {
        progress: standalone::BackupProgress,
        operation: TrackedOperation,
    },
    Converting {
        target: String,
        archive: Option<String>,
    },
    Failed {
        message: String,
        target: Option<String>,
        archive: Option<String>,
    },
}

enum Conversion {
    Migrated,
    UnityBusy,
}

impl LegacyMigration {
    pub(super) fn can_start(&self) -> bool {
        let Phase::Review {
            copy,
            backup_dir: Some(_),
        } = &self.phase
        else {
            return false;
        };
        self.choice != ProjectBackupType::Copy || copy.is_some()
    }
}

fn unity_busy(env: &AppEnv, project: &str) -> bool {
    let path = Path::new(project);
    unity::is_unity_running(path) || env.unity_state.is_launching(path)
}

impl ProjectsView {
    fn available_project(&self, path: &str) -> Option<&TauriProject> {
        let ProjectListState::Loaded(projects) = &self.state else {
            return None;
        };
        projects
            .projects()
            .iter()
            .find(|p| p.path() == path && p.is_exists() && p.is_valid())
    }

    pub(crate) fn open_project_packages(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.loading() || !self.library_open() {
            return;
        }
        let Some(project) = self.available_project(path) else {
            return;
        };
        match PackageAction::for_project(project) {
            PackageAction::Manage => return self.open_manage(path.to_owned(), cx),
            PackageAction::Migrate => {}
            _ => return,
        }
        if unity_busy(&self.env, path) {
            self.push_toast(
                ToastKind::Error,
                self.tr("projects:toast:close unity before migration"),
                cx,
            );
            return;
        }

        let project = project.clone();
        let source = PathBuf::from(path);
        let env = self.env.clone();
        let preview = self.env.tokio.spawn(async move {
            let folder = preview_migration_folder(&source).await;
            let settings = env.settings.load(&env.io).await?;
            let backup_dir = settings
                .project_backup_path()
                .map(str::to_owned)
                .unwrap_or_else(alcom_core::utils::default_backup_path);
            Ok::<_, RustError>((folder.map(|p| p.to_string_lossy().into_owned()), backup_dir))
        });
        let task = cx.spawn(async move |view, cx| {
            let result = preview
                .await
                .unwrap_or_else(|e| Err(RustError::unrecoverable(e)));
            let _ = view.update(cx, |v, cx| {
                let Some(ProjectDialog::LegacyMigration(d)) = &mut v.dialog else {
                    return;
                };
                if !matches!(d.phase, Phase::Review { .. }) {
                    return;
                }
                match result {
                    Ok((copy, backup_dir)) => {
                        d.phase = Phase::Review {
                            copy,
                            backup_dir: Some(backup_dir),
                        };
                        cx.notify();
                    }
                    Err(err) => v.legacy_migration_failed(err, cx),
                }
            });
        });
        self.dialog = Some(ProjectDialog::LegacyMigration(LegacyMigration {
            project,
            choice: ProjectBackupType::Copy,
            phase: Phase::Review {
                copy: None,
                backup_dir: None,
            },
            task,
        }));
        cx.notify();
    }

    pub(super) fn dismiss_legacy_migration(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::LegacyMigration(d)) = &self.dialog else {
            return;
        };
        match &d.phase {
            Phase::Preparing { operation, .. } if d.choice == ProjectBackupType::BackupArchive => {
                operation.cancel();
                self.dialog = None;
                self.push_backup_outcome_toast(standalone::StandaloneBackupOutcome::Cancelled, cx);
            }
            Phase::Review { .. } | Phase::Failed { .. } => self.dialog = None,
            Phase::Preparing { .. } | Phase::Converting { .. } => return,
        }
        cx.notify();
    }

    pub(super) fn start_legacy_migration(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::LegacyMigration(d)) = &self.dialog else {
            return;
        };
        if !d.can_start() {
            return;
        }
        let source = d.project.path().to_owned();
        if !self
            .available_project(&source)
            .is_some_and(|p| PackageAction::for_project(p) == PackageAction::Migrate)
        {
            self.dialog = None;
            self.push_toast(
                ToastKind::Error,
                self.language
                    .ui("migration.project_no_longer_available_migration"),
                cx,
            );
            return;
        }
        if unity_busy(&self.env, &source) {
            self.dialog = None;
            self.push_toast(
                ToastKind::Error,
                self.tr("projects:toast:close unity before migration"),
                cx,
            );
            return;
        }
        let choice = d.choice;
        if choice == ProjectBackupType::None {
            self.convert_legacy_project(source, None, cx);
            return;
        }

        let env = self.env.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let events = tx.clone();
        let path = source.clone();
        let operation = spawn_task(&self.env.tokio, &tx, &CancelToken::new(), async move {
            if choice == ProjectBackupType::Copy {
                standalone::run_migration_copy(&env.settings, &env.io, &path, events).await
            } else {
                standalone::run_standalone_backup(
                    &env.settings,
                    &env.config,
                    &env.io,
                    &path,
                    &events,
                )
                .await
            }
        });
        let Some(ProjectDialog::LegacyMigration(d)) = &mut self.dialog else {
            return;
        };
        d.phase = Phase::Preparing {
            progress: standalone::BackupProgress::initial(),
            operation,
        };
        let lang = self.language;
        d.task = cx.spawn(async move |view, cx| {
            let result = loop {
                match rx.recv().await {
                    Some(TaskEvent::Started) => {}
                    Some(TaskEvent::Progress(snapshot)) => {
                        let _ = view.update(cx, |v, cx| {
                            if let Some(ProjectDialog::LegacyMigration(d)) = &mut v.dialog
                                && let Phase::Preparing { progress, .. } = &mut d.phase {
                                progress.adopt(snapshot);
                                cx.notify();
                            }
                        });
                    }
                    Some(TaskEvent::Finished(result)) => break result,
                    None => break Err(RustError::unrecoverable_str(lang.ui("migration.migration_preparation_stopped_unexpectedly"))),
                }
            };
            let _ = view.update(cx, |v, cx| {
                if !matches!(&v.dialog, Some(ProjectDialog::LegacyMigration(d)) if matches!(d.phase, Phase::Preparing { .. })) {
                    return;
                }
                match result {
                    Ok(copy) if choice == ProjectBackupType::Copy => v.convert_legacy_project(copy, None, cx),
                    Ok(archive) => v.convert_legacy_project(source, Some(archive), cx),
                    Err(err) => v.legacy_migration_failed(err, cx),
                }
            });
        });
        cx.notify();
    }

    fn convert_legacy_project(
        &mut self,
        target: String,
        archive: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(ProjectDialog::LegacyMigration(d)) = &mut self.dialog else {
            return;
        };
        d.phase = Phase::Converting {
            target: target.clone(),
            archive,
        };
        let env = self.env.clone();
        let conversion = self.env.tokio.spawn(async move {
            // A cold repository cache may have no SDK yet. Wait for the
            // catalog, then recheck the target after the backup and download.
            let packages = env
                .packages
                .load_fully(&env.settings, &env.io, &env.http, &env.config)
                .await?;
            if unity_busy(&env, &target) {
                return Ok(Conversion::UnityBusy);
            }
            migrate_project_to_vpm_with_packages(
                &env.settings,
                packages.collection(),
                &env.io,
                &env.http,
                target,
            )
            .await?;
            Ok::<_, RustError>(Conversion::Migrated)
        });
        d.task = cx.spawn(async move |view, cx| {
            let result = conversion
                .await
                .unwrap_or_else(|e| Err(RustError::unrecoverable(e)));
            let _ = view.update(cx, |v, cx| v.finish_legacy_migration(result, cx));
        });
        cx.notify();
    }

    fn finish_legacy_migration(
        &mut self,
        result: Result<Conversion, RustError>,
        cx: &mut Context<Self>,
    ) {
        let Some(ProjectDialog::LegacyMigration(d)) = &self.dialog else {
            return;
        };
        let Phase::Converting { target, archive } = &d.phase else {
            return;
        };
        match result {
            Err(err) => self.legacy_migration_failed(err, cx),
            Ok(Conversion::UnityBusy) => {
                let archive = archive.clone();
                let message = self
                    .tr("projects:toast:close unity before migration")
                    .to_string();
                if let Some(ProjectDialog::LegacyMigration(d)) = &mut self.dialog {
                    d.phase = Phase::Failed {
                        message,
                        target: None,
                        archive,
                    };
                }
                self.refresh(cx);
            }
            Ok(Conversion::Migrated) => {
                let target = target.clone();
                if d.choice == ProjectBackupType::Copy {
                    self.library.favorites = false;
                    self.library.filter = Filter::All;
                    self.set_search_query("", cx);
                } else if let Some(zip) = archive {
                    self.push_backup_outcome_toast(
                        standalone::StandaloneBackupOutcome::Succeeded(zip.clone()),
                        cx,
                    );
                }
                self.refresh(cx);
                self.open_manage(target, cx);
                self.push_toast(
                    ToastKind::Success,
                    self.tr("projects:toast:project migrated"),
                    cx,
                );
            }
        }
    }

    fn legacy_migration_failed(&mut self, err: RustError, cx: &mut Context<Self>) {
        let message = match err {
            RustError::Unrecoverable { message } | RustError::Handleable { message, .. } => message,
            RustError::Localizable(e) => {
                let values = e.args.iter().fold(Values::new(), |values, (k, v)| {
                    values.var(k.as_str(), v.clone())
                });
                self.tr_rich(&e.id, &values).0.to_string()
            }
        };
        let Some(ProjectDialog::LegacyMigration(d)) = &mut self.dialog else {
            return;
        };
        let (target, archive) = match &d.phase {
            Phase::Converting { target, archive } => (Some(target.clone()), archive.clone()),
            _ => (None, None),
        };
        d.phase = Phase::Failed {
            message,
            target,
            archive,
        };
        self.refresh(cx);
    }
}

#[cfg(test)]
mod tests;
