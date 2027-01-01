// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Prompt {
    pub(super) fn removal(
        self,
        modal: &mut ResourceDialog,
        d: &dialogs::RemoveDialogState,
        name: String,
        cx: &mut Context<ProjectsView>,
    ) {
        let c = self.c;
        modal.title = self.c.language.ui("common.remove_project");
        modal.locked = d.pending;
        let trash = d.trash && d.is_exists;
        let project = format!("{name} · {}", d.project_path);
        let notice = div().id("removal-notice");
        modal.body = self
            .body()
            .child(if d.pending {
                notice.static_text(c.language.ui("projects.removing_project"))
            } else if trash {
                let warning = c.language.ui("projects.trash_warning");
                notice.alert(warning).child(warning)
            } else {
                notice.static_text(c.language.ui("projects.remove_hint"))
            })
            .child(
                self.path(name, d.project_path.clone())
                    .id("project-to-remove")
                    .role(gpui::Role::Label)
                    .aria_value(project),
            )
            .when(d.is_exists && !d.pending, |body| {
                body.child(
                    line()
                        .id("trash-folder")
                        .control(self.c.language.ui("projects.also_move_folder_trash"), c)
                        .role(gpui::Role::CheckBox)
                        .aria_toggled(trash.into())
                        .debug_selector(|| "trash-folder".into())
                        .gap(px(10.))
                        .text_color(if trash { c.danger } else { c.text })
                        .cursor_pointer()
                        .child(check(c, trash, false))
                        .child(
                            div()
                                .flex_1()
                                .child(self.c.language.ui("projects.also_move_folder_trash")),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(ProjectDialog::Remove(d)) = &mut v.dialog
                                && d.is_exists
                                && !d.pending
                            {
                                d.trash = !d.trash;
                                cx.notify();
                            }
                        })),
                )
            })
            .when_some(d.directory_removal_error.clone(), |body, err| {
                body.child(
                    div()
                        .id("removal-error")
                        .text_color(c.danger)
                        .alert(err.clone())
                        .child(err),
                )
            });
        let action = if !trash {
            self.c.language.ui("projects.remove_from_list")
        } else if d.directory_removal_error.is_some() {
            self.c.language.ui("common.try_again")
        } else {
            self.c.language.ui("projects.move_to_trash")
        };
        modal.buttons.push(
            self.button("confirm-removal", action, Tone::Danger)
                .on_click(cx.listener(move |v, _, _, cx| v.remove_from_list(trash, cx))),
        );
    }
}

impl ProjectsView {
    pub(super) fn name_field(
        &self,
        p: Prompt,
        label: &'static str,
        text: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let c = p.c;
        let focus = self.dialog_field_fh.as_ref().unwrap().clone();
        let active = focus.is_focused(w);
        let selected = active && self.library.query_selected;
        let input = line()
            .id("project-name")
            .debug_selector(|| "project-name".into())
            .reveal_on_tab()
            .track_focus(&focus.clone().tab_stop(true))
            .role(gpui::Role::TextInput)
            .aria_label(label)
            .aria_value(text.to_owned())
            .h(px(40.))
            .w_full()
            .px(px(11.))
            .rounded(px(9.))
            .bg(c.field)
            .border_1()
            .border_color(if active { c.accent } else { c.border })
            .cursor_text()
            .text_color(c.text)
            .child(
                div()
                    .truncate()
                    .when(selected, |d| d.bg(c.tint))
                    .child(text.to_owned()),
            )
            .when(active && !selected, |d| {
                d.child(div().w_px().h(px(17.)).bg(c.accent))
            })
            .on_click(cx.listener(|v, _, w, cx| {
                v.library.query_selected = false;
                if let Some(f) = &v.dialog_field_fh {
                    f.focus(w, cx);
                }
                cx.notify();
            }))
            .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => (),
                    "enter" => {
                        match &v.dialog {
                            Some(ProjectDialog::Rename(d))
                                if d.saving.is_none()
                                    && dialogs::rename_save_enabled(&d.initial, &d.name) =>
                            {
                                v.rename_save(cx)
                            }
                            Some(ProjectDialog::Copy(d)) if d.copying.is_none() => {
                                v.copy_create(cx)
                            }
                            _ => (),
                        }
                        cx.stop_propagation();
                    }
                    _ => v.query_key(e, w, cx),
                }
            }));
        column()
            .gap(px(7.))
            .child(p.label(label))
            .child(FocusedFieldElement::new(focus, cx.entity().clone(), input))
    }

    pub(super) fn copy_prompt(
        &self,
        p: Prompt,
        modal: &mut ResourceDialog,
        d: &dialogs::CopyDialogState,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let c = p.c;
        let destination = d
            .location
            .join(d.name_raw.trim())
            .to_string_lossy()
            .into_owned();
        if let Some(progress) = &d.copying {
            modal.title = self.language.ui("migration.copying_project");
            modal.locked = true;
            modal.body = p
                .body()
                .child(p.path(self.language.ui("common.project_folder"), destination))
                .child(p.progress(
                    progress.proceed,
                    progress.total,
                    self.language.ui("projects.copying_files"),
                ))
                .child(
                    self.language
                        .ui("projects.keep_alcom_open_until_copy_complete"),
                );
            return;
        }
        modal.title = self.language.ui("common.copy_project");
        let (color, hint) = match dialogs::copy_name_hint(&d.check) {
            Some((dialogs::CopyHintColor::Success, _)) => {
                (c.accent, self.language.ui("projects.ready_to_copy").into())
            }
            Some((dialogs::CopyHintColor::Destructive, key)) => (c.danger, self.tr(key)),
            Some((dialogs::CopyHintColor::Warning, key)) => (c.warning, self.tr(key)),
            None => (
                c.sub,
                self.language
                    .ui("projects.checking_the_project_name")
                    .into(),
            ),
        };
        modal.body = p
            .body()
            .child(self.name_field(
                p,
                self.language.ui("common.project_name"),
                &d.name_raw,
                w,
                cx,
            ))
            .child(
                column()
                    .gap(px(7.))
                    .child(p.label(self.language.ui("common.location")))
                    .child(
                        line()
                            .gap(px(9.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(d.location.to_string_lossy().into_owned()),
                            )
                            .child(
                                p.button(
                                    "pick-copy-location",
                                    self.language.ui("common.browse"),
                                    Tone::Solid,
                                )
                                .on_click(cx.listener(|v, _, _, cx| v.pick_copy_location(cx))),
                            ),
                    ),
            )
            .child(p.path(self.language.ui("common.project_folder"), destination))
            .child(div().text_color(color).text_size(px(13.)).child(hint));
        let enabled = dialogs::valid_project_name(&d.check);
        modal.buttons.push(
            p.button(
                "confirm-copy",
                self.language.ui("common.copy_project"),
                Tone::Primary,
            )
            .when(!enabled, |b| b.opacity(0.45).unavailable(self.language))
            .when(enabled, |b| {
                b.on_click(cx.listener(|v, _, _, cx| v.copy_create(cx)))
            }),
        );
    }

    pub(super) fn reconcile_prompt(
        &self,
        p: Prompt,
        modal: &mut ResourceDialog,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let ProjectListState::Loaded(projects) = &self.state else {
            return None;
        };
        let c = p.c;
        let narrow = w.viewport_size().width < px(480.);
        modal.title = self.language.ui("projects.reconcile_project_lists");
        modal.width = 560.;
        modal.cancel = self.language.ui("projects.check_later");
        let mut body = p.body().child(self.language.ui("projects.reconcile_hint"));
        for (group, label, paths) in [
            (
                "vcc",
                self.language.ui("projects.only_in_vcc"),
                projects
                    .only_in_vcc()
                    .iter()
                    .map(|r| r.path().to_owned())
                    .collect::<Vec<_>>(),
            ),
            (
                "alcom",
                self.language.ui("projects.only_in_alcom"),
                projects
                    .only_in_vrc_get()
                    .iter()
                    .map(|r| r.path().to_owned())
                    .collect::<Vec<_>>(),
            ),
        ] {
            if paths.is_empty() {
                continue;
            }
            let mut header = line()
                .gap(px(6.))
                .flex_wrap()
                .justify_between()
                .child(p.label(label));
            if paths.len() > 1 {
                header = header.child(line().gap(px(4.)).children([true, false].map(|keep| {
                    let paths = paths.clone();
                    c.button(
                        SharedString::from(format!("{group}-{keep}")),
                        if keep {
                            self.language.ui("projects.keep_all")
                        } else {
                            self.language.ui("projects.remove_all")
                        },
                        None,
                        if keep { Tone::Bare } else { Tone::BareDanger },
                        31.,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        for path in &paths {
                            if v.keep_projects.contains(path) != keep {
                                v.toggle_mismatch_keep(path);
                            }
                        }
                        cx.notify();
                    }))
                })));
            }
            let mut section = column().gap(px(8.)).child(header);
            for path in paths {
                let keep = self.keep_projects.contains(&path);
                let tools = line()
                    .flex_shrink_0()
                    .gap(px(5.))
                    .children([true, false].map(|choose| {
                        let path = path.clone();
                        let tone = match (choose == keep, choose) {
                            (true, true) => Tone::Active,
                            (true, false) => Tone::Danger,
                            (false, true) => Tone::Bare,
                            (false, false) => Tone::BareDanger,
                        };
                        c.button(
                            SharedString::from(format!("reconcile-{choose}-{path}")),
                            if choose {
                                self.language.ui("projects.keep")
                            } else {
                                self.language.ui("common.remove")
                            },
                            (choose == keep).then_some(Icon::Check),
                            tone,
                            32.,
                        )
                        .aria_description(path.clone())
                        .aria_toggled((choose == keep).into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.keep_projects.contains(&path) != choose {
                                v.toggle_mismatch_keep(&path);
                            }
                            cx.notify();
                        }))
                    }));
                section = section.child(
                    if narrow { column() } else { line() }
                        .gap(px(8.))
                        .bg(c.field)
                        .rounded(px(9.))
                        .border_1()
                        .border_color(c.border)
                        .p(px(11.))
                        .child(
                            column()
                                .when(!narrow, |d| d.flex_1())
                                .child(p.label(dialogs::name_from_path(&path)))
                                .child(div().text_size(px(12.5)).child(path)),
                        )
                        .child(tools),
                );
            }
            body = body.child(section);
        }
        modal.body = body;
        modal.buttons.push(
            p.button(
                "apply-reconciliation",
                self.language.ui("packages.apply_changes"),
                Tone::Primary,
            )
            .on_click(cx.listener(|v, _, _, cx| v.apply_mismatch(cx))),
        );
        Some(())
    }
}
