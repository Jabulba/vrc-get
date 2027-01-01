// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Prompt {
    pub(super) fn recheck(self, pending: bool) -> Stateful<Div> {
        self.button(
            "check-installation",
            if pending {
                self.c.language.ui("common.checking")
            } else {
                self.c.language.ui("common.check_installation")
            },
            Tone::Primary,
        )
        .when(pending, |b| b.opacity(0.6).unavailable(self.c.language))
    }

    pub(super) fn missing_editor(self, version: &str, not_found: bool) -> Div {
        let instructions = self.c.language.message(
            "unity.missing_version",
            Values::new().var("version", version.to_string()),
        );
        self.body()
            .child(div().id("required-editor").static_text(instructions))
            .when(not_found, |d| {
                let error = self.c.language.message(
                    "unity.still_missing",
                    Values::new().var("version", version.to_string()),
                );
                d.child(
                    self.warning(error.clone())
                        .id("editor-still-missing")
                        .alert(error),
                )
            })
    }

    pub(super) fn hub_link(self) -> Stateful<Div> {
        self.c
            .button(
                "open-unity-hub",
                self.c.language.ui("common.open_unity_hub"),
                Some(Icon::ExternalLink),
                Tone::Solid,
                self.s.control,
            )
            .debug_selector(|| "open-unity-hub".into())
    }

    pub(super) fn editor(self, version: &str, path: &str, selected: bool) -> Div {
        self.choice(selected).child(
            column()
                .flex_1()
                .child(self.label(format!("Unity {version}")))
                .child(div().text_size(px(13.)).child(path.to_owned())),
        )
    }
}

impl ProjectsView {
    pub(super) fn unity_prompt(
        &self,
        p: Prompt,
        modal: &mut ResourceDialog,
        dialog: &ProjectDialog,
        cx: &mut Context<Self>,
    ) {
        let c = p.c;
        match dialog {
            ProjectDialog::UnityInstall(d) => {
                modal.title = self.language.ui("migration.unity_editor_missing");
                modal.body = p.missing_editor(&d.expected_version, d.not_found).when(
                    d.revision.is_some(),
                    |body| {
                        body.child(
                            p.hub_link()
                                .on_click(cx.listener(|v, _, _, cx| v.unity_install_open_hub(cx))),
                        )
                    },
                );
                modal
                    .buttons
                    .push(p.recheck(d.rechecking).when(!d.rechecking, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| v.unity_install_recheck(cx)))
                    }));
            }
            ProjectDialog::UnityAskRevision(d) => {
                modal.title = self.language.ui("unity.use_another_unity_edition");

                let message = self.language.message(
                    if d.china {
                        "unity.chinese_edition"
                    } else {
                        "unity.international_edition"
                    },
                    Values::new().var("version", d.expected_version.clone()),
                );
                modal.body = p
                    .body()
                    .child(message)
                    .child(p.label(format!("Unity {}", d.alternative_version)));
                modal.buttons.push(
                    p.button(
                        "use-alternative",
                        self.language.ui("unity.use_this_editor"),
                        Tone::Primary,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.unity_ask_revision_choose(true, cx))),
                );
            }
            ProjectDialog::UnitySelector(d) => {
                modal.title = self.language.ui("common.choose_unity_editor");
                modal.body = p
                    .body()
                    .child(
                        self.language
                            .ui("unity.multiple_editors_match_project_choose_one"),
                    )
                    .children(d.installations.iter().enumerate().map(|(i, installation)| {
                        let path = installation.path.clone();
                        p.editor(
                            &installation.version,
                            &path,
                            d.selected.as_ref() == Some(&path),
                        )
                        .id(("editor", i))
                        .control(
                            self.language.message(
                                "migration.editor_path",
                                Values::new()
                                    .var("version", installation.version.to_string())
                                    .var("path", path.to_string()),
                            ),
                            c,
                        )
                        .role(gpui::Role::RadioButton)
                        .aria_toggled((d.selected.as_ref() == Some(&path)).into())
                        .debug_selector(move || format!("editor-{i}"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(ProjectDialog::UnitySelector(d)) = &mut v.dialog {
                                d.selected = Some(path.clone());
                                cx.notify();
                            }
                        }))
                    }))
                    .child(
                        line()
                            .id("remember-editor")
                            .control(self.language.ui("unity.remember_for_this_project"), c)
                            .role(gpui::Role::CheckBox)
                            .aria_toggled(d.keep_using.into())
                            .debug_selector(|| "remember-editor".into())
                            .text_color(c.text)
                            .gap(px(10.))
                            .cursor_pointer()
                            .child(check(c, d.keep_using, false))
                            .child(self.language.ui("unity.remember_for_this_project"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(ProjectDialog::UnitySelector(d)) = &mut v.dialog {
                                    d.keep_using = !d.keep_using;
                                    cx.notify();
                                }
                            })),
                    );
                modal.buttons.push(
                    p.button(
                        "open-editor",
                        self.language.ui("common.open_unity"),
                        Tone::Primary,
                    )
                    .when(d.selected.is_none(), |b| {
                        b.opacity(0.45).unavailable(self.language)
                    })
                    .when(d.selected.is_some(), |b| {
                        b.on_click(cx.listener(|v, _, _, cx| v.unity_selector_continue(cx)))
                    }),
                );
            }
            ProjectDialog::UnityDependency(d) => {
                let Some(solutions) = d.solutions() else {
                    return p.rosetta_prompt(modal, d, cx);
                };
                modal.width = 560.;
                modal.cancel = self.language.ui("common.close");
                modal.title = self.language.ui("unity.unity_needs_libxml2");
                modal.body = self.libxml2_panel(p, solutions, d, cx).child(
                    line()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(
                            p.button(
                                "continue-once",
                                self.language.ui("common.continue_anyway"),
                                Tone::Warning,
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.unity_dependency_continue(cx))),
                        )
                        .child(
                            p.button(
                                "always-continue",
                                self.language.ui("unity.always_continue"),
                                Tone::Warning,
                            )
                            .on_click(
                                cx.listener(|v, _, _, cx| v.unity_dependency_always_continue(cx)),
                            ),
                        ),
                );
                let pending = d.rechecking.is_some();
                modal.buttons.push(p.recheck(pending).when(!pending, |b| {
                    b.on_click(cx.listener(|v, _, _, cx| v.unity_dependency_recheck(cx)))
                }));
            }
            _ => unreachable!("only Unity dialogs are routed here"),
        }
    }
}
