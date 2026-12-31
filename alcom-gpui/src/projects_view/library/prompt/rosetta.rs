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
                modal.title = "Unity needs Rosetta 2";
                body.child(format!("Rosetta 2 lets {editor} run tools built for Intel Macs. macOS will ask you to confirm the installation."))
            }
            DependencyStep::RosettaRequested => {
                modal.title = "Finish installing Rosetta 2";
                let task = if migration {
                    "continue the migration".to_owned()
                } else {
                    format!("open {editor}")
                };
                body.child(format!("Follow the instructions in the macOS window. When installation finishes, return here to {task}."))
            }
            DependencyStep::StillMissing => {
                modal.title = "Rosetta 2 wasn’t detected";
                body.child(self.warning("If macOS is still installing Rosetta 2, wait for it to finish and check again. Otherwise, reopen the installer."))
            }
            DependencyStep::RosettaRequestFailed => {
                modal.title = "Couldn’t open the installer";
                body.child(self.warning("Try opening the macOS installer again. If you’ve already installed Rosetta 2, choose Other options to check."))
            }
        };

        let c = self.c;
        let open = state.rosetta_options_open;
        let toggle = line()
            .id("rosetta-options")
            .control("Other options", c)
            .aria_expanded(open)
            .when(state.busy(), |d| d.unavailable())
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
            .child("Other options")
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
            "Checking…"
        } else if migration {
            "Check and migrate"
        } else {
            "Check and open Unity"
        };
        let verify = matches!(
            state.step,
            DependencyStep::RosettaRequested | DependencyStep::StillMissing
        );
        let install = if state.installing_rosetta.is_some() {
            "Opening installer…"
        } else if verify {
            "Reopen the installer"
        } else if state.step == DependencyStep::RosettaRequestFailed {
            "Try again"
        } else {
            "Install Rosetta 2"
        };
        let action =
            |button: Stateful<Div>, handler: fn(&mut ProjectsView, &mut Context<ProjectsView>)| {
                if state.busy() {
                    button.opacity(0.55).unavailable()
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
                        "Ask macOS to show the installation window again.",
                        false,
                    ),
                    ProjectsView::unity_dependency_install_rosetta,
                )
            } else {
                action(
                    self.rosetta_option(
                        "check-installation",
                        check,
                        "Use this if you’ve already installed Rosetta 2.",
                        false,
                    ),
                    ProjectsView::unity_dependency_recheck,
                )
            };
            let (label, warning) = if migration {
                (
                    "Migrate without Rosetta 2",
                    "Unity may freeze during migration.",
                )
            } else {
                (
                    "Open without Rosetta 2",
                    "Unity may freeze while opening this project.",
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
