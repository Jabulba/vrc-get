// SPDX-License-Identifier: MPL-2.0

use super::*;
use resources::ResourceDialog;

impl ProjectsView {
    pub(in crate::projects_view) fn local_dialog(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let screen = self.packages.as_mut()?;
        if !screen.local_dialog_open() {
            return None;
        }
        let focus = screen
            .local
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if !focus.contains_focused(window, cx) {
            focus.focus(window, cx);
        }
        let screen = self.packages.as_ref()?;
        let mut dialog = ResourceDialog {
            title: c.language.ui("local.add_user_packages"),
            width: 520.,
            focus,
            body: div()
                .text_color(c.sub)
                .child(c.language.ui("local.checking_package_folders")),
            locked: false,
            cancel: c.language.ui("common.cancel"),
            buttons: Vec::new(),
        };
        if let Some(PackagesDialog::RemoveUserPackage(remove)) = screen.dialog() {
            let projects = eligible_projects(&self.state);
            let results = screen.local_results(&projects);
            let row = results.rows.iter().find(|r| r.folder.path == remove.path);
            let copies = row.map(|r| r.installed.len()).unwrap_or_default();
            dialog.title = c.language.ui("local.remove_package_from_list");
            dialog.width = 465.;
            let notice = if copies == 0 {
                c.language.ui("local.remove_hint").to_owned()
            } else {
                c.language.quantity("local.remove_in_use", copies)
            };
            dialog.body = column()
                .gap(px(16.))
                .child(
                    line()
                        .gap(px(12.))
                        .when_some(row, |d, row| d.child(local_icon(row.folder, c, 42.)))
                        .child(
                            column()
                                .flex_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(15.))
                                        .child(remove.display_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(c.sub)
                                        .child(remove.path.clone()),
                                ),
                        ),
                )
                .child(div().text_color(c.sub).child(notice));
            dialog.buttons.push(
                c.button(
                    "unregister-package",
                    c.language.ui("projects.remove_from_list"),
                    None,
                    Tone::Danger,
                    s.control,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let screen = this.packages.as_mut().unwrap();
                    screen.local.dismiss();
                    screen.confirm_remove_user_package();
                    cx.notify();
                })),
            );
        } else if let Some(choices) = &screen.local.review {
            let selected = choices.iter().filter(|r| r.selected).count();
            dialog.body = self.folder_review(choices, c, cx);
            let label = match selected {
                0 => c.language.ui("local.add_packages").into(),

                n => c.language.quantity("local.add_count", n),
            };
            dialog.buttons.push(
                c.button("register-folders", label, None, Tone::Primary, s.control)
                    .when(selected == 0, |b| b.opacity(0.45).unavailable(c.language))
                    .when(selected > 0, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.packages.as_mut().unwrap().register_folders();
                            cx.notify();
                        }))
                    }),
            );
        }
        self.resource_dialog(dialog, c, s, window, cx)
    }

    fn folder_review(&self, choices: &[local::Choice], c: Palette, cx: &mut Context<Self>) -> Div {
        let screen = self.packages.as_ref().unwrap();
        let parent = choices
            .first()
            .and_then(|choice| choice.path.parent())
            .filter(|root| {
                choices
                    .iter()
                    .all(|choice| choice.path.parent() == Some(*root))
            });
        let prefix = parent
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| c.language.ui("local.selected_folders").to_string());
        let mut list = column()
            .rounded(px(9.))
            .border_1()
            .border_color(c.border)
            .overflow_hidden()
            .child(
                line()
                    .rounded_t(px(8.))
                    .px(px(14.))
                    .h(px(41.))
                    .bg(c.soft)
                    .gap(px(10.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(mark(Icon::FolderOpen, 17., c.text))
                    .child(div().truncate().child(prefix)),
            );
        for (index, choice) in choices.iter().enumerate() {
            let valid = choice.package.is_ok();
            let selected = choice.selected;
            let name = choice.package.as_ref().ok().or_else(|| {
                screen
                    .user_packages_load_state()
                    .data()?
                    .iter()
                    .find(|p| choice.path == Path::new(&p.path))
                    .map(|p| &p.package)
            });
            let title = if parent.is_some() {
                choice
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                choice.path.display().to_string()
            };
            let label = name
                .map(|p| {
                    p.display_name
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(&p.name)
                })
                .filter(|name| *name != title);
            let status = match &choice.package {
                Ok(info) => line().child(
                    code(version_string(&info.version), c)
                        .px(px(6.))
                        .py(px(2.))
                        .text_color(c.text),
                ),
                Err(reason) => {
                    let duplicate = *reason == "packages.already_added";
                    let ink = if duplicate { c.sub } else { c.warning };
                    line()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(ink)
                        .child(mark(
                            if duplicate {
                                Icon::Check
                            } else {
                                Icon::CircleAlert
                            },
                            14.,
                            ink,
                        ))
                        .child(div().min_w_0().child(c.language.ui(reason)))
                }
            };
            let icon = if selected {
                c.accent
            } else if valid {
                c.warning
            } else {
                c.dim
            };
            let entry = line()
                .id(("candidate-folder", index))
                .control(choice.path.to_string_lossy().into_owned(), c)
                .role(gpui::Role::CheckBox)
                .aria_toggled(selected.into())
                .when(!valid, |d| d.unavailable(c.language))
                .flex_shrink_0()
                .line_height(px(18.))
                .border_t_1()
                .border_color(c.border)
                .gap(px(11.))
                .min_h(px(46.))
                .py(px(8.))
                .px(px(14.))
                .text_size(px(13.))
                .when(selected, |d| d.bg(c.wash))
                .when(valid, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(c.soft))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(candidate) = this
                                .packages
                                .as_mut()
                                .unwrap()
                                .local
                                .review
                                .as_mut()
                                .and_then(|rows| rows.get_mut(index))
                            {
                                candidate.selected = !candidate.selected;
                                cx.notify();
                            }
                        }))
                })
                .child(style::check(c, selected, false).when(!valid, |d| d.opacity(0.48)))
                .child(mark(Icon::Folder, 18., icon))
                .child(
                    column()
                        .flex_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if valid { c.text } else { c.sub })
                                .child(title),
                        )
                        .when_some(label, |d, label| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(c.sub)
                                    .child(label.to_owned()),
                            )
                        }),
                )
                .child(status.max_w(gpui::relative(0.44)));
            list = list.child(entry);
        }
        column()
            .gap(px(16.))
            .child(
                div().text_color(c.sub).child(
                    c.language
                        .ui("local.choose_one_more_folders_containing_package"),
                ),
            )
            .child(list)
            .child(
                div().text_size(px(12.5)).text_color(c.sub).child(
                    c.language
                        .ui("local.adding_folders_list_leaves_projects_unchanged"),
                ),
            )
    }
}
