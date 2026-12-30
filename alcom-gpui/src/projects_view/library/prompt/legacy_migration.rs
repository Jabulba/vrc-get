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
                modal.title = "Migrate legacy project";
                let mut options = column().gap(px(8.));
                for choice in [Copy, BackupArchive, ProjectBackupType::None] {
                    let path = match choice {
                        Copy if backup_dir.is_some() && copy.is_none() => {
                            Some("No available copy destination.".into())
                        }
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
                modal.body = body.child(p.warning("SDK migration can affect scenes and packages. Your Unity version stays the same.")).child(options);
                modal.buttons.push(
                    p.button("confirm-legacy-migration", "Migrate", Tone::Primary)
                        .when(!d.can_start(), |b| b.opacity(0.45).cursor_default())
                        .when(d.can_start(), |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.start_legacy_migration(cx)))
                        }),
                );
            }
            Phase::Preparing { progress, .. } => {
                modal.locked = d.choice == Copy;
                modal.title = if modal.locked {
                    "Copying project"
                } else {
                    "Creating backup"
                };
                modal.body = body
                    .child(p.progress(
                        progress.proceed,
                        progress.total,
                        progress.last_proceed_line(),
                    ))
                    .child(if modal.locked {
                        "Migration will continue in the copy."
                    } else {
                        "Cancel now to leave the original unchanged."
                    });
            }
            Phase::Converting { target, archive } => {
                modal.title = "Migrating to VPM";
                modal.locked = true;
                modal.body = body
                    .child(p.path(if d.choice == Copy { "Project copy" } else { "Original project" }, target.clone()))
                    .when_some(archive.clone(), |body, zip| body.child(p.path("Backup saved", zip)))
                    .child("Resolving packages and installing the VRChat SDK. Keep ALCOM open and Unity closed.");
            }
            Phase::Failed {
                message,
                target,
                archive,
            } => {
                modal.title = "Migration couldn’t finish";
                modal.cancel = "Close";
                modal.body = body
                    .child(p.warning(message.clone()))
                    .child(if target.is_none() {
                        "Migration didn’t start. The original project is unchanged."
                    } else if d.choice == Copy {
                        "The original is unchanged. Check the copy before using it."
                    } else {
                        "Check the original project before opening it in Unity. Some files may have changed."
                    })
                    .when_some(target.clone(), |body, path| body.child(p.path(if d.choice == Copy { "Project copy" } else { "Original project" }, path)))
                    .when_some(archive.clone(), |body, zip| body.child(p.path("Backup saved", zip)));
            }
        }
    }
}
