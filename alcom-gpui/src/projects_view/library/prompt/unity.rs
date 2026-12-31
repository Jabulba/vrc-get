// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Prompt {
    pub(super) fn recheck(self, pending: bool) -> Stateful<Div> {
        self.button(
            "check-installation",
            if pending {
                "Checking…"
            } else {
                "Check installation"
            },
            Tone::Primary,
        )
        .when(pending, |b| b.opacity(0.6).unavailable())
    }

    pub(super) fn missing_editor(self, version: &str, not_found: bool) -> Div {
        self.body()
            .child(format!("This project needs Unity {version}. Install the matching editor in Unity Hub, then check again."))
            .when(not_found, |d| d.child(self.warning(format!("Unity {version} still couldn’t be found."))))
    }

    pub(super) fn hub_link(self) -> Stateful<Div> {
        self.c
            .button(
                "open-unity-hub",
                "Open Unity Hub",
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
                modal.title = "Unity editor missing";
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
                modal.title = "Use another Unity edition?";
                let edition = if d.china { "Chinese" } else { "international" };
                let message = format!(
                    "Unity {} isn’t installed. ALCOM found the {edition} edition of this editor.",
                    d.expected_version
                );
                modal.body = p
                    .body()
                    .child(message)
                    .child(p.label(format!("Unity {}", d.alternative_version)));
                modal.buttons.push(
                    p.button("use-alternative", "Use this editor", Tone::Primary)
                        .on_click(cx.listener(|v, _, _, cx| v.unity_ask_revision_choose(true, cx))),
                );
            }
            ProjectDialog::UnitySelector(d) => {
                modal.title = "Choose Unity editor";
                modal.body = p
                    .body()
                    .child("Multiple editors match this project. Choose one to open it.")
                    .children(d.installations.iter().enumerate().map(|(i, installation)| {
                        let path = installation.path.clone();
                        p.editor(
                            &installation.version,
                            &path,
                            d.selected.as_ref() == Some(&path),
                        )
                        .id(("editor", i))
                        .control(format!("Unity {} at {path}", installation.version), c)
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
                            .control("Remember for this project", c)
                            .role(gpui::Role::CheckBox)
                            .aria_toggled(d.keep_using.into())
                            .debug_selector(|| "remember-editor".into())
                            .text_color(c.text)
                            .gap(px(10.))
                            .cursor_pointer()
                            .child(check(c, d.keep_using, false))
                            .child("Remember for this project")
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(ProjectDialog::UnitySelector(d)) = &mut v.dialog {
                                    d.keep_using = !d.keep_using;
                                    cx.notify();
                                }
                            })),
                    );
                modal.buttons.push(
                    p.button("open-editor", "Open Unity", Tone::Primary)
                        .when(d.selected.is_none(), |b| b.opacity(0.45).unavailable())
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
                modal.cancel = "Close";
                modal.title = "Unity needs libxml2";
                modal.body = self.libxml2_panel(p, solutions, d, cx).child(
                    line()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(
                            p.button("continue-once", "Continue anyway", Tone::Warning)
                                .on_click(
                                    cx.listener(|v, _, _, cx| v.unity_dependency_continue(cx)),
                                ),
                        )
                        .child(
                            p.button("always-continue", "Always continue", Tone::Warning)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.unity_dependency_always_continue(cx)
                                })),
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
