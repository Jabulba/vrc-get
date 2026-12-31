// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Prompt {
    pub(super) fn rosetta_prompt(
        self,
        modal: &mut ResourceDialog,
        state: &UnityDependencyDialogState,
        cx: &mut Context<ProjectsView>,
    ) {
        let migration = matches!(state.origin, UnityDependencyOrigin::Migration);
        let editor = state
            .unity_version
            .as_ref()
            .map(|version| format!("Unity {version}"))
            .unwrap_or_else(|| "Unity".into());
        modal.width = 496.;
        let body = self.body();
        let body = match state.step {
            DependencyStep::Initial => {
                modal.title = self.c.language.ui("unity.unity_needs_rosetta_2");
                body.child(self.c.language.message(
                    "unity.rosetta_explanation",
                    crate::i18n::Values::new().var("editor", (editor).to_string()),
                ))
            }
            DependencyStep::RosettaRequested => {
                modal.title = self.c.language.ui("unity.finish_installing_rosetta_2");
                body.child(if migration {
                    self.c.language.ui("unity.rosetta_migrate").to_string()
                } else {
                    self.c
                        .language
                        .message("unity.rosetta_open", Values::new().var("editor", editor))
                })
            }
            DependencyStep::StillMissing => {
                modal.title = self.c.language.ui("unity.rosetta_2_wasnt_detected");
                body.child(
                    self.warning(
                        self.c
                            .language
                            .ui("unity.macos_still_installing_rosetta_2_wait"),
                    ),
                )
            }
            DependencyStep::RosettaRequestFailed => {
                modal.title = self.c.language.ui("unity.couldnt_open_the_installer");
                body.child(
                    self.warning(
                        self.c
                            .language
                            .ui("unity.try_opening_macos_installer_again_youve"),
                    ),
                )
            }
        };

        let c = self.c;
        let open = state.rosetta_options_open;
        let toggle = line()
            .id("rosetta-options")
            .control(self.c.language.ui("unity.other_options"), c)
            .aria_expanded(open)
            .when(state.busy(), |d| d.unavailable(self.c.language))
            .debug_selector(|| "rosetta-options".into())
            .gap(px(6.))
            .h(px(28.))
            .self_start()
            .text_color(c.sub)
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(mark(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                16.,
                c.sub,
            ))
            .child(self.c.language.ui("unity.other_options"))
            .when(!state.busy(), |d| {
                d.cursor_pointer()
                    .hover(move |h| h.text_color(c.text))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(ProjectDialog::UnityDependency(d)) = &mut v.dialog {
                            d.rosetta_options_open = !d.rosetta_options_open;
                            cx.notify();
                        }
                    }))
            });

        let check = if state.rechecking.is_some() {
            self.c.language.ui("common.checking")
        } else if migration {
            self.c.language.ui("unity.check_and_migrate")
        } else {
            self.c.language.ui("unity.check_and_open_unity")
        };
        let verify = matches!(
            state.step,
            DependencyStep::RosettaRequested | DependencyStep::StillMissing
        );
        let install = if state.installing_rosetta.is_some() {
            self.c.language.ui("unity.opening_installer")
        } else if verify {
            self.c.language.ui("unity.reopen_the_installer")
        } else if state.step == DependencyStep::RosettaRequestFailed {
            self.c.language.ui("common.try_again")
        } else {
            self.c.language.ui("unity.install_rosetta_2")
        };
        let action =
            |button: Stateful<Div>, handler: fn(&mut ProjectsView, &mut Context<ProjectsView>)| {
                if state.busy() {
                    button.opacity(0.55).unavailable(self.c.language)
                } else {
                    button.on_click(cx.listener(move |v, _, _, cx| handler(v, cx)))
                }
            };
        let mut options = column().gap(px(8.)).child(toggle);
        if open {
            let alternate = if verify {
                action(
                    self.rosetta_option(
                        "install-rosetta",
                        install,
                        self.c
                            .language
                            .ui("unity.ask_macos_show_installation_window_again"),
                        false,
                    ),
                    ProjectsView::unity_dependency_install_rosetta,
                )
            } else {
                action(
                    self.rosetta_option(
                        "check-installation",
                        check,
                        self.c
                            .language
                            .ui("unity.use_youve_already_installed_rosetta_2"),
                        false,
                    ),
                    ProjectsView::unity_dependency_recheck,
                )
            };
            let (label, warning) = if migration {
                (
                    self.c.language.ui("unity.migrate_without_rosetta_2"),
                    self.c
                        .language
                        .ui("unity.unity_may_freeze_during_migration"),
                )
            } else {
                (
                    self.c.language.ui("unity.open_without_rosetta_2"),
                    self.c
                        .language
                        .ui("unity.unity_may_freeze_while_opening_project"),
                )
            };
            options = options.child(alternate).child(action(
                self.rosetta_option("continue-once", label, warning, true),
                ProjectsView::unity_dependency_continue,
            ));
        }
        modal.body = body.child(options);
        modal.buttons.push(if verify {
            action(
                self.button("check-installation", check, Tone::Primary),
                ProjectsView::unity_dependency_recheck,
            )
        } else {
            action(
                self.button("install-rosetta", install, Tone::Primary),
                ProjectsView::unity_dependency_install_rosetta,
            )
        });
    }

    fn rosetta_option(
        self,
        id: &'static str,
        label: &'static str,
        hint: &'static str,
        warning: bool,
    ) -> Stateful<Div> {
        let c = self.c;
        let (icon, ink, border) = if warning {
            (Icon::TriangleAlert, c.warning, c.warning)
        } else {
            (Icon::RefreshCw, c.sub, c.accent)
        };
        line()
            .id(id)
            .control(label, c)
            .aria_description(hint)
            .debug_selector(move || id.into())
            .cursor_pointer()
            .gap(px(11.))
            .p(px(12.))
            .rounded(px(9.))
            .bg(c.field)
            .border_1()
            .border_color(c.border)
            .hover(move |h| h.border_color(border))
            .child(mark(icon, 17., ink))
            .child(
                column()
                    .flex_1()
                    .gap(px(2.))
                    .child(self.label(label).when(warning, |d| d.text_color(c.warning)))
                    .child(div().text_size(px(13.)).line_height(px(18.)).child(hint)),
            )
            .child(mark(Icon::ChevronRight, 16., c.dim))
    }
}
