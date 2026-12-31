// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::manage::migration::ProjectBackupType;
use legacy::Phase;

impl ProjectsView {
    pub(super) fn legacy_migration_prompt(
        &self,
        p: Prompt,
        modal: &mut ResourceDialog,
        d: &LegacyMigration,
        cx: &mut Context<Self>,
    ) {
        use ProjectBackupType::{BackupArchive, Copy};
        modal.width = 520.;
        let project = &d.project;
        let header = line()
            .gap(px(12.))
            .child(self.artwork(project, 40., false).w(px(48.)).rounded(px(8.)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(p.label(collection::title(project).to_owned()).truncate())
                    .child(
                        div()
                            .text_size(px(12.5))
                            .child(format!("Unity\u{a0}{}  ·  SDK3 → VPM", project.unity())),
                    ),
            );
        let body = p.body().child(header);
        match &d.phase {
            Phase::Review { copy, backup_dir } => {
                modal.title = self.language.ui("migration.migrate_legacy_project");
                let mut options = column().gap(px(8.));
                for choice in [Copy, BackupArchive, ProjectBackupType::None] {
                    let path = match choice {
                        Copy if backup_dir.is_some() && copy.is_none() => Some(
                            self.language
                                .ui("migration.no_available_copy_destination")
                                .into(),
                        ),
                        Copy => copy.clone(),
                        BackupArchive => backup_dir.clone(),
                        ProjectBackupType::None => Some(project.path().to_owned()),
                    };
                    options = options.child(
                        p.migration_choice(choice, choice == d.choice, path)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(ProjectDialog::LegacyMigration(d)) = &mut v.dialog
                                    && matches!(d.phase, Phase::Review { .. })
                                {
                                    d.choice = choice;
                                    cx.notify();
                                }
                            })),
                    );
                }
                modal.body = body
                    .child(
                        p.warning(
                            self.language
                                .ui("migration.sdk_migration_can_affect_scenes_packages"),
                        ),
                    )
                    .child(options);
                modal.buttons.push(
                    p.button(
                        "confirm-legacy-migration",
                        self.language.ui("common.migrate"),
                        Tone::Primary,
                    )
                    .when(!d.can_start(), |b| {
                        b.opacity(0.45).unavailable(self.language)
                    })
                    .when(d.can_start(), |b| {
                        b.on_click(cx.listener(|v, _, _, cx| v.start_legacy_migration(cx)))
                    }),
                );
            }
            Phase::Preparing { progress, .. } => {
                modal.locked = d.choice == Copy;
                modal.title = if modal.locked {
                    self.language.ui("migration.copying_project")
                } else {
                    self.language.ui("migration.creating_backup")
                };
                modal.body = body
                    .child(p.progress(
                        progress.proceed,
                        progress.total,
                        progress.last_proceed_line(p.c.language),
                    ))
                    .child(if modal.locked {
                        self.language
                            .ui("migration.migration_will_continue_in_the_copy")
                    } else {
                        self.language
                            .ui("migration.cancel_now_leave_original_unchanged")
                    });
            }
            Phase::Converting { target, archive } => {
                modal.title = self.language.ui("migration.migrating_to_vpm");
                modal.locked = true;
                modal.body = body
                    .child(p.path(
                        if d.choice == Copy {
                            self.language.ui("migration.project_copy")
                        } else {
                            self.language.ui("migration.original_project")
                        },
                        target.clone(),
                    ))
                    .when_some(archive.clone(), |body, zip| {
                        body.child(p.path(self.language.ui("migration.backup_saved"), zip))
                    })
                    .child(
                        self.language
                            .ui("migration.resolving_packages_installing_vrchat_sdk_keep"),
                    );
            }
            Phase::Failed {
                message,
                target,
                archive,
            } => {
                modal.title = self.language.ui("migration.migration_couldnt_finish");
                modal.cancel = self.language.ui("common.close");
                modal.body = body
                    .child(p.warning(message.clone()))
                    .child(if target.is_none() {
                        self.language
                            .ui("migration.migration_didnt_start_original_project_unchanged")
                    } else if d.choice == Copy {
                        self.language
                            .ui("migration.original_unchanged_check_copy_before_using")
                    } else {
                        self.language
                            .ui("migration.check_original_project_before_opening_unity")
                    })
                    .when_some(target.clone(), |body, path| {
                        body.child(p.path(
                            if d.choice == Copy {
                                self.language.ui("migration.project_copy")
                            } else {
                                self.language.ui("migration.original_project")
                            },
                            path,
                        ))
                    })
                    .when_some(archive.clone(), |body, zip| {
                        body.child(p.path(self.language.ui("migration.backup_saved"), zip))
                    });
            }
        }
    }
}
