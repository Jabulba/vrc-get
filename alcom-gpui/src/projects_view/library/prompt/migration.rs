// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::manage::{
    migration::{
        ChangeUnityKind, ConfirmDialogKind, ProjectBackupType, confirm_dialog_backup_choices,
    },
    migration_flow::MigrationFlow,
    workspace::FilterChange,
};

impl Prompt {
    pub(super) fn prerelease(self, modal: &mut ResourceDialog, cx: &mut Context<ProjectsView>) {
        modal.title = self.c.language.ui("migration.show_prerelease_packages");
        modal.body = self
            .body()
            .child(
                self.c
                    .language
                    .ui("migration.include_prerelease_versions_package_lists_across"),
            )
            .child(
                self.warning(
                    self.c
                        .language
                        .ui("migration.prerelease_versions_may_be_less_stable"),
                ),
            );
        modal.buttons.push(
            self.button(
                "enable-prerelease",
                self.c.language.ui("common.show_prereleases"),
                Tone::Primary,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(m) = &mut v.manage {
                    m.prerelease_confirm = false;
                    m.change_filters(FilterChange::Prerelease(true), cx);
                }
            })),
        );
    }

    pub(super) fn migration_choice(
        self,
        choice: ProjectBackupType,
        selected: bool,
        destination: Option<String>,
    ) -> Stateful<Div> {
        let (title, hint) = match choice {
            ProjectBackupType::Copy => (
                self.c.language.ui("migration.migrate_a_copy"),
                self.c
                    .language
                    .ui("migration.keep_original_open_new_project"),
            ),
            ProjectBackupType::BackupArchive => (
                self.c.language.ui("migration.back_up_and_migrate"),
                self.c
                    .language
                    .ui("migration.save_zip_before_changing_original"),
            ),
            ProjectBackupType::None => (
                self.c.language.ui("migration.migrate_in_place"),
                self.c
                    .language
                    .ui("migration.change_original_without_creating_backup"),
            ),
        };
        let id = format!("migration-{choice:?}");
        let mut prompt = self;
        if choice == ProjectBackupType::None && selected {
            prompt.c.accent = self.c.warning;
            prompt.c.wash = self.c.warning.opacity(0.08);
        }
        prompt
            .choice(selected)
            .id(SharedString::from(id.clone()))
            .control(title, self.c)
            .role(gpui::Role::RadioButton)
            .aria_toggled(selected.into())
            .debug_selector(move || id.clone())
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(self.label(title))
                    .child(div().text_size(px(13.)).child(hint))
                    .when_some(destination.filter(|_| selected), |d, path| {
                        d.child(
                            div()
                                .debug_selector(|| {
                                    let name =
                                        std::path::Path::new(&path).file_name().unwrap_or_default();
                                    format!("migration-folder-{}", name.to_string_lossy())
                                })
                                .text_size(px(12.5))
                                .text_color(prompt.c.accent)
                                .child(path),
                        )
                    }),
            )
    }

    fn confirmation(
        self,
        modal: &mut ResourceDialog,
        flow: &MigrationFlow,
        kind: ConfirmDialogKind,
        header: Div,
        cx: &mut Context<ProjectsView>,
    ) {
        use ProjectBackupType::Copy;
        let choices = confirm_dialog_backup_choices(kind);
        let selected = flow.backup_type.filter(|b| choices.contains(b)).unwrap_or(
            if choices.contains(&Copy) {
                Copy
            } else {
                choices[0]
            },
        );
        let mut body = self.body().child(header);
        if kind == ConfirmDialogKind::Migration {
            body = body.child(self.warning(
                gpui::text!(self.c.language.ui("migration.changing_editor_sdk_can_break_scenes")),
            ));
            let mut options = column().gap(px(8.));
            for choice in [
                Copy,
                ProjectBackupType::BackupArchive,
                ProjectBackupType::None,
            ] {
                if !choices.contains(&choice) {
                    continue;
                }
                options = options.child(
                    self.migration_choice(
                        choice,
                        selected == choice,
                        flow.copy_preview.clone().filter(|_| choice == Copy),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(flow) = v.manage.as_mut().and_then(|m| m.migration.as_mut())
                            && let MigrationPhase::ConfirmBackup { dialog_kind } = flow.phase
                            && confirm_dialog_backup_choices(dialog_kind).contains(&choice)
                        {
                            flow.backup_type = Some(choice);
                            cx.notify();
                        }
                    })),
                );
            }
            body = body.child(options);
        } else {
            let warning = match flow.data.kind {
                ChangeUnityKind::DowngradeMajor | ChangeUnityKind::DowngradePatchOrMinor => {
                    self.c.language.ui("migration.downgrade_warning")
                }
                ChangeUnityKind::ChangeChina => self.c.language.ui("migration.edition_warning"),
                _ if flow.data.is_vrc && flow.data.kind == ChangeUnityKind::UpgradeMajor => {
                    self.c.language.ui("migration.sdk_warning")
                }
                _ => self.c.language.ui("migration.version_warning"),
            };
            body = body
                .child(gpui::text!(warning))
                .when(
                    flow.data.is_vrc && !flow.data.is_target_version_supported_by_vrc,
                    |d| {
                        d.child(self.warning(gpui::text!(
                            self.c.language.ui("migration.unsupported_warning")
                        )))
                    },
                )
                .child(self.label(gpui::text!(self.c.language.ui("migration.backup_warning"))));
        }
        modal.body = body;
        modal.buttons.push(
            self.button(
                "confirm-migration",
                if kind == ConfirmDialogKind::VersionChange {
                    self.c.language.ui("common.change_version")
                } else {
                    self.c.language.ui("common.migrate")
                },
                Tone::Primary,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(m) = &mut v.manage
                    && let Some(flow) = &m.migration
                    && let MigrationPhase::ConfirmBackup { dialog_kind } = flow.phase
                    && confirm_dialog_backup_choices(dialog_kind).contains(&selected)
                {
                    m.migration_choose_backup_type(selected, cx);
                }
            })),
        );
    }
}

impl ProjectsView {
    pub(super) fn migration_prompt(
        &self,
        p: Prompt,
        modal: &mut ResourceDialog,
        flow: &MigrationFlow,
        cx: &mut Context<Self>,
    ) {
        modal.title = self.language.ui("migration.change_unity_version");
        modal.locked = !flow.can_cancel();
        modal.width = 520.;
        let target = &flow.target_version;
        let current = self
            .manage
            .as_ref()
            .and_then(|m| m.load.data())
            .map(|d| d.details.unity_str.as_str());
        let versions = current.map_or_else(
            || format!("Unity {target}"),
            |from| format!("Unity {from} → {target}"),
        );
        let header = line()
            .gap(px(12.))
            .when_some(self.managed_project(), |row, project| {
                row.child(self.artwork(project, 40., false).w(px(48.)).rounded(px(8.)))
            })
            .child(
                column()
                    .flex_1()
                    .child(p.label(gpui::text!(self.managed_name())))
                    .child(gpui::text!(versions)),
            );
        match &flow.phase {
            MigrationPhase::UnityNotFound {
                install_link,
                rechecking,
                not_found,
            } => {
                modal.title = self.language.ui("migration.unity_editor_missing");
                modal.body = p.missing_editor(target, *not_found).when_some(
                    install_link.clone(),
                    |body, link| {
                        body.child(p.hub_link().on_click(cx.listener(move |_, _, _, _| {
                            if let Err(err) = os::open_that(link.as_str()) {
                                log::error!("failed to open Unity Hub: {err}");
                            }
                        })))
                    },
                );
                modal
                    .buttons
                    .push(p.recheck(*rechecking).when(!*rechecking, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| {
                            if let Some(m) = &mut v.manage {
                                m.migration_retry_find_unity(cx);
                            }
                        }))
                    }));
            }
            MigrationPhase::ConfirmBackup { dialog_kind } => {
                p.confirmation(modal, flow, *dialog_kind, header, cx)
            }
            MigrationPhase::SelectUnity { installations } => {
                modal.title = self.language.ui("common.choose_unity_editor");
                modal.body =
                    p.body()
                        .child(header)
                        .child(
                            self.language
                                .ui("migration.select_the_editor_to_start_migration"),
                        )
                        .children(installations.iter().enumerate().map(
                            |(i, (path, version, _))| {
                                p.editor(version, path, flow.unity_path.as_ref() == Some(path))
                                    .id(("migration-editor", i))
                                    .control(
                                        self.language.message(
                                            "migration.editor_path",
                                            Values::new()
                                                .var("version", version.to_string())
                                                .var("path", path.to_string()),
                                        ),
                                        p.c,
                                    )
                                    .role(gpui::Role::RadioButton)
                                    .aria_toggled((flow.unity_path.as_ref() == Some(path)).into())
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if let Some(flow) =
                                            v.manage.as_mut().and_then(|m| m.migration.as_mut())
                                            && let MigrationPhase::SelectUnity { installations } =
                                                &flow.phase
                                            && let Some((path, _, _)) = installations.get(i)
                                        {
                                            flow.unity_path = Some(path.clone());
                                            cx.notify();
                                        }
                                    }))
                            },
                        ));
                let selected = installations
                    .iter()
                    .position(|(path, _, _)| flow.unity_path.as_ref() == Some(path));
                modal.buttons.push(
                    p.button(
                        "continue-migration",
                        self.language.ui("common.migrate"),
                        Tone::Primary,
                    )
                    .when(selected.is_none(), |b| {
                        b.opacity(0.45).unavailable(self.language)
                    })
                    .when_some(selected, |b, i| {
                        b.on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(m) = &mut v.manage {
                                m.migration_select_unity(i, cx);
                            }
                        }))
                    }),
                );
            }
            MigrationPhase::Copying { progress, .. }
            | MigrationPhase::BackingUp { progress, .. } => {
                let copy = matches!(flow.phase, MigrationPhase::Copying { .. });
                modal.title = if copy {
                    self.language.ui("migration.copying_project")
                } else {
                    self.language.ui("migration.creating_backup")
                };
                modal.body = p
                    .body()
                    .child(header)
                    .child(p.progress(
                        progress.proceed,
                        progress.total,
                        progress.last_proceed_line(p.c.language),
                    ))
                    .child(
                        self.language
                            .ui("migration.keep_alcom_open_until_step_finishes"),
                    );
            }
            MigrationPhase::Migrating { .. } => {
                modal.title = self.language.ui("migration.migrating_project");
                modal.body = p.body().child(header).child(
                    self.language
                        .ui("migration.updating_vrchat_sdk_keep_alcom_open"),
                );
            }
            MigrationPhase::CallingUnity { output, .. } => {
                modal.title = self.language.ui("migration.finalizing_migration");
                modal.body = p
                    .body()
                    .child(header)
                    .child(
                        self.language
                            .ui("migration.keep_alcom_open_while_unity_finishes"),
                    )
                    .when(!output.lines().is_empty(), |body| {
                        body.child(
                            column()
                                .bg(p.c.field)
                                .rounded(px(8.))
                                .p(px(10.))
                                .font_family(crate::i18n::RichStyle::default().mono_family)
                                .text_size(px(12.))
                                .children(
                                    output.lines().iter().map(|l| div().child(l.text.clone())),
                                ),
                        )
                    });
            }
            MigrationPhase::ConfirmDeps { .. } | MigrationPhase::DependencyDialog => unreachable!(),
        }
    }
}
