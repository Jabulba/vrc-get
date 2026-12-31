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
        modal.title = "Show prerelease packages?";
        modal.body = self.body().child("Include prerelease versions in package lists across all projects. You can change this later in Settings.")
            .child(self.warning("Prerelease versions may be less stable."));
        modal.buttons.push(
            self.button("enable-prerelease", "Show prereleases", Tone::Primary)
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
                "Migrate a copy",
                "Keep the original and open the new project.",
            ),
            ProjectBackupType::BackupArchive => (
                "Back up and migrate",
                "Save a ZIP before changing the original.",
            ),
            ProjectBackupType::None => (
                "Migrate in place",
                "Change the original without creating a backup.",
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
            body = body.child(self.warning("Changing the editor or SDK can break scenes and packages. Choose how to protect your work."));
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
                        (choice == Copy).then(|| format!("{}-Migrated", flow.project_path)),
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
                    "Unity doesn’t support downgrades. Opening this project in an older editor can break it."
                }
                ChangeUnityKind::ChangeChina => {
                    "Switching between Chinese and international editions can change scripts and rebuild the Library folder."
                }
                _ if flow.data.is_vrc && flow.data.kind == ChangeUnityKind::UpgradeMajor => {
                    "This upgrade changes the VRChat SDK and may change scripts and rebuild the Library folder."
                }
                _ => "Changing Unity versions may change scripts and rebuild the Library folder.",
            };
            body = body.child(warning)
                .when(flow.data.is_vrc && !flow.data.is_target_version_supported_by_vrc,|d|
                    d.child(self.warning("VRChat doesn’t support this editor version. You won’t be able to upload content from it.")))
                .child(self.label("This changes the original project in place. Back it up before continuing."));
        }
        modal.body = body;
        modal.buttons.push(
            self.button(
                "confirm-migration",
                if kind == ConfirmDialogKind::VersionChange {
                    "Change version"
                } else {
                    "Migrate"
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
        modal.title = "Change Unity version";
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
                    .child(p.label(self.managed_name()))
                    .child(versions),
            );
        match &flow.phase {
            MigrationPhase::UnityNotFound {
                install_link,
                rechecking,
                not_found,
            } => {
                modal.title = "Unity editor missing";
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
                modal.title = "Choose Unity editor";
                modal.body =
                    p.body()
                        .child(header)
                        .child("Select the editor to start migration.")
                        .children(installations.iter().enumerate().map(
                            |(i, (path, version, _))| {
                                p.editor(version, path, flow.unity_path.as_ref() == Some(path))
                                    .id(("migration-editor", i))
                                    .control(format!("Unity {version} at {path}"), p.c)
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
                    p.button("continue-migration", "Migrate", Tone::Primary)
                        .when(selected.is_none(), |b| b.opacity(0.45).unavailable())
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
                    "Copying project"
                } else {
                    "Creating backup"
                };
                modal.body = p
                    .body()
                    .child(header)
                    .child(p.progress(
                        progress.proceed,
                        progress.total,
                        progress.last_proceed_line(),
                    ))
                    .child("Keep ALCOM open until this step finishes.");
            }
            MigrationPhase::Migrating { .. } => {
                modal.title = "Migrating project";
                modal.body = p
                    .body()
                    .child(header)
                    .child("Updating the VRChat SDK. Keep ALCOM open until migration finishes.");
            }
            MigrationPhase::CallingUnity { output, .. } => {
                modal.title = "Finalizing migration";
                modal.body = p
                    .body()
                    .child(header)
                    .child("Keep ALCOM open while Unity finishes importing the project.")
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
