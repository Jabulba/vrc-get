// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects::unity_dependency::{package_command, solution_title};
use alcom_core::unity_dependency::libxml2::Libxml2Solution;

impl ProjectsView {
    pub(super) fn libxml2_panel(
        &self,
        p: Prompt,
        solutions: &[Libxml2Solution],
        state: &UnityDependencyDialogState,
        cx: &mut Context<Self>,
    ) -> Div {
        let c = p.c;
        let key = if solutions.is_empty() {
            "projects:dialog:libxml2 required description without workarounds"
        } else {
            "projects:dialog:libxml2 required description"
        };
        let text = |key, values: &Values| {
            self.env
                .locales
                .translate_rich(self.language, key, values)
                .to_plain_text()
        };
        let mut body = p
            .body()
            .child(text(key, &Values::new()))
            .when(state.step == DependencyStep::StillMissing, |d| {
                d.child(p.warning(self.tr("projects:dialog:libxml2 still not installed")))
            });
        for (i, solution) in solutions.iter().enumerate() {
            let (key, values) = solution_title(solution);
            let open = state.accordion_open == Some(i);
            let header = line()
                .id(("dependency-option", i))
                .control(text(key, &values), c)
                .aria_expanded(open)
                .cursor_pointer()
                .gap(px(10.))
                .child(p.label(text(key, &values)).flex_1())
                .child(mark(
                    if open {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    16.,
                    c.sub,
                ))
                .on_click(
                    cx.listener(move |v, _, _, cx| v.unity_dependency_toggle_solution(i, cx)),
                );
            let mut card = column()
                .gap(px(10.))
                .rounded(px(9.))
                .border_1()
                .border_color(c.border)
                .p(px(12.))
                .bg(c.field)
                .child(header);
            if open {
                let details = column().gap(px(9.)).text_size(px(13.));
                let (details, command) = match solution {
                    Libxml2Solution::Bundled => {
                        let button = p
                            .button(
                                "use-bundled",
                                self.language.ui("migration.use_bundled_libxml2"),
                                Tone::Solid,
                            )
                            .on_click(
                                cx.listener(|v, _, _, cx| v.unity_dependency_use_bundled(cx)),
                            );
                        (
                            details
                                .child(text("projects:dialog:libxml2 bundled", &values))
                                .child(
                                    p.warning(self.tr("projects:dialog:libxml2 bundled warning")),
                                )
                                .child(line().child(button)),
                            None,
                        )
                    }
                    Libxml2Solution::DebPackage | Libxml2Solution::RpmPackage => {
                        let details =
                            details.child(text("projects:dialog:libxml2 symlink package", &values));
                        if let Some(Some(saved)) = state.saved_packages.get(i) {
                            (
                                details.child(
                                    self.tr("projects:dialog:libxml2 install saved package"),
                                ),
                                Some(saved.install_command().to_owned()),
                            )
                        } else {
                            let saving = state.saving_package == Some(i);
                            let button = p
                                .button(
                                    "save-package",
                                    if saving {
                                        self.language.ui("migration.saving")
                                    } else {
                                        self.language.ui("migration.save_package")
                                    },
                                    Tone::Solid,
                                )
                                .when(saving, |b| b.opacity(0.55).unavailable(self.language))
                                .when(!saving, |b| {
                                    b.on_click(cx.listener(move |v, _, _, cx| {
                                        v.unity_dependency_save_package(i, cx)
                                    }))
                                });
                            (details.child(line().child(button)), None)
                        }
                    }
                    Libxml2Solution::ManualSymlink { command } => (
                        details.child(text("projects:dialog:libxml2 create symlink", &values)),
                        Some(command.clone()),
                    ),
                    Libxml2Solution::PacmanLibxml2Legacy
                    | Libxml2Solution::DnfCompatPackage { .. } => (
                        details.child(text("projects:dialog:libxml2 install package", &values)),
                        package_command(solution).map(|(_, cmd)| cmd),
                    ),
                };
                card = card.child(details.when_some(command, |d, command| {
                    let copy = p
                        .button("copy-command", self.language.ui("common.copy"), Tone::Solid)
                        .on_click(cx.listener({
                            let command = command.clone();
                            move |v, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    command.clone(),
                                ));
                                v.push_toast(
                                    ToastKind::Normal,
                                    v.tr("projects:toast:command copied"),
                                    cx,
                                );
                            }
                        }));
                    d.child(
                        line()
                            .gap(px(9.))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_color(c.text)
                                    .font_family(crate::i18n::RichStyle::default().mono_family)
                                    .child(command),
                            )
                            .child(copy),
                    )
                }));
            }
            body = body.child(card);
        }
        body
    }
}
