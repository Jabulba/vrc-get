// SPDX-License-Identifier: MPL-2.0

//! The library and the package manager share project artwork, launch state,
//! display preferences and navigation. The resolver stays in ManageScreen.

mod controls;
mod review;
mod table;
#[cfg(test)]
pub(super) mod tests;

use super::*;
use crate::manage::{
    changes::{RequestedOperation, is_upgrading_majorly},
    migration::migration_requests_for,
    render::{self, MenuProbe},
    rows::{PackageLatestInfo, PackageRowInfo, to_version_string},
    view::{ManageLoad, ManageScreen, OpPhase},
    workspace::{Results, Scope, Tab},
};
use gpui::{Rgba, rgb, rgba};
use style::{Tone, check, mark};

fn line() -> Div {
    div().flex().items_center().min_w_0()
}

fn badge(c: Rgba, label: impl Into<SharedString>) -> Div {
    line()
        .flex_shrink_0()
        .rounded(px(5.))
        .h(px(20.))
        .px(px(6.))
        .bg(c.opacity(0.14))
        .text_color(c)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(11.))
        .child(label.into())
}

impl ProjectsView {
    pub(super) fn managed_project(&self) -> Option<&TauriProject> {
        let path = &self.manage.as_ref()?.project_path;
        let ProjectListState::Loaded(projects) = &self.state else {
            return None;
        };
        projects.projects().iter().find(|p| p.path() == path)
    }

    pub(super) fn managed_name(&self) -> String {
        self.managed_project()
            .map(|p| collection::title(p).to_owned())
            .unwrap_or_else(|| {
                let m = self.manage.as_ref().unwrap();
                m.load
                    .data()
                    .and_then(|data| data.details.display_name.clone())
                    .unwrap_or_else(|| {
                        PathBuf::from(&m.project_path)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
            })
    }

    pub(in crate::projects_view) fn manager_body(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = self.manage.as_mut().unwrap();
        m.package_list();
        let search = m.search_fh.get_or_insert_with(|| cx.focus_handle()).clone();
        let m = self.manage.as_ref().unwrap();
        let path = m.project_path.clone();
        let probe = MenuProbe::new("manage-project-chevron");
        let trigger = c
            .button("project-actions", "", Some(Icon::Ellipsis), Tone::Bare, 30.)
            .aria_label(c.language.ui("packages.project_actions"))
            .on_click(probe.click(&cx.entity().downgrade(), |m, b, cx| {
                m.project_menu_below = b;
                m.refresh_project_unity_path(cx);
                cx.notify();
            }));
        let back = if self.library.favorites {
            c.language.ui("packages.favorites")
        } else {
            c.language.ui("common.projects")
        };
        let breadcrumb_width = style::label_width(window, back, 13.5)
            + style::label_width(window, c.language.ui("common.backup"), 13.5)
            + style::label_width(window, c.language.ui("packages.manage_project"), 14.)
            + 155.;
        let breadcrumb = line()
            .w_full()
            .flex_shrink_0()
            .h(px(32.))
            .text_color(c.sub)
            .child(
                c.button(
                    "back-to-library",
                    back,
                    Some(Icon::ArrowLeft),
                    Tone::Bare,
                    31.,
                )
                .px(px(4.))
                .on_click(cx.listener(|this, _, _, cx| this.open_projects(cx))),
            )
            .when(s.inner > breadcrumb_width.max(390.), |d| {
                d.child(
                    div()
                        .mx(px(10.))
                        .child(mark(Icon::ChevronRight, 13., c.dim)),
                )
                .child(c.language.ui("packages.manage_project"))
            })
            .child(div().flex_1())
            .child(
                c.button(
                    "manager-backup",
                    c.language.ui("common.backup"),
                    Some(Icon::Archive),
                    Tone::Bare,
                    31.,
                )
                .px(px(9.))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.open_backup_dialog(path.clone(), cx)),
                ),
            )
            .child(probe.wrap(trigger));
        let mut body = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .text_color(c.text)
            .text_size(px(14.))
            .line_height(px(19.))
            .child(breadcrumb)
            .child(self.project_banner(c, s, cx));
        let Some(data) = m.load.data() else {
            return body.child(self.package_load_status(c, s, cx));
        };
        let mut notices = Vec::new();
        if data.details.should_resolve {
            let message = c
                .language
                .ui("packages.this_project_has_missing_dependencies");
            notices.push(
                line()
                    .gap(px(10.))
                    .w_full()
                    .child(mark(Icon::CircleAlert, 17., c.warning))
                    .child(div().flex_1().child(message))
                    .child(
                        c.button(
                            "resolve-project",
                            c.language.ui("packages.resolve"),
                            None,
                            Tone::Solid,
                            30.,
                        )
                        .aria_description(message)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                                m.request_operation(RequestedOperation::Resolve, cx);
                            }
                        })),
                    ),
            );
        }
        for (i, request) in migration_requests_for(&data.details, &data.unity_versions)
            .into_iter()
            .enumerate()
        {
            // Unity 6 is optional for a current 2022 project. Keep it at
            // the top of the version picker, alongside the installed editors.
            if data.details.unity.0 == 2022
                && matches!(
                    request.card,
                    crate::manage::view::MigrationCard::Major { .. }
                )
            {
                continue;
            }
            let label = match request.card {
                crate::manage::view::MigrationCard::China => "packages.switch_unity",
                crate::manage::view::MigrationCard::Major { .. } => "packages.migrate_unity",
                crate::manage::view::MigrationCard::Patch { .. } => "packages.update_unity",
            };
            notices.push(
                line()
                    .gap(px(10.))
                    .w_full()
                    .child(mark(Icon::Info, 17., c.sub))
                    .child(div().flex_1().child(c.language.message(
                        label,
                        Values::new().var("version", request.target_version.to_string()),
                    )))
                    .child(
                        c.button(
                            ("manager-migrate", i),
                            c.language.ui("common.migrate"),
                            None,
                            Tone::Solid,
                            30.,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                                m.start_migration(
                                    request.target_version.clone(),
                                    request.may_use_china_variant,
                                    this.language,
                                    cx,
                                );
                            }
                        })),
                    ),
            );
        }
        if !notices.is_empty() {
            body = body.child(
                div()
                    .id("package-notices")
                    .max_h(px(100.))
                    .overflow_y_scroll()
                    .mt(px(10.))
                    .rounded(px(9.))
                    .bg(c.card)
                    .px(px(12.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(notices),
            );
        }
        let results = Results::new(m);
        body.child(self.package_heading(&results, c, s, cx))
            .child(self.package_toolbar(&results, search, c, s, window, cx))
            .child(self.package_table(&results, c, s, window, cx))
    }

    fn package_load_status(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let mut message = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .text_color(c.sub);
        if let ManageLoad::Failed(error) = &self.manage.as_ref().unwrap().load {
            message = message
                .child(c.language.ui("packages.couldnt_load_packages"))
                .child(error.clone())
                .child(
                    c.button(
                        "retry-packages",
                        c.language.ui("common.retry"),
                        Some(Icon::RefreshCw),
                        Tone::Solid,
                        s.control,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(m) = this.manage.as_mut() {
                            m.load(cx)
                        }
                    })),
                );
        } else {
            message = message.child(c.language.ui("packages.loading_packages"));
        }
        message
    }

    fn project_banner(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let m = self.manage.as_ref().unwrap();
        let p = self.managed_project();
        let covered = !self.library.prefs.hide_covers
            && p.is_some_and(|p| self.library.prefs.covers.contains_key(p.path()));
        let stack = s.inner < 540.;
        let h = if stack {
            122.
        } else if s.compact {
            84.
        } else {
            118.
        };
        let ink = if covered { rgb(0xffffff) } else { c.text };
        let sub = if covered { rgb(0xe7ecf7) } else { c.sub };
        let path = m.project_path.clone();
        let project_name = self.managed_name();
        let name = line()
            .gap(px(14.))
            .flex_1()
            .when(!covered && !stack, |d| {
                d.when_some(p, |d, p| {
                    let size = if s.compact { 46. } else { 60. };
                    d.child(self.artwork(p, size, false).w(px(size)).rounded(px(10.)))
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(if s.compact { 3. } else { 8. }))
                    .child(
                        div()
                            .id("managed-project-name")
                            .role(gpui::Role::Heading)
                            .aria_label(format!(
                                "{} · {project_name}",
                                c.language.ui("packages.manage_project")
                            ))
                            .a11y_synthetic_children(crate::widgets::live_region(
                                gpui::accesskit::Live::Polite,
                            ))
                            .text_color(ink)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(if stack {
                                22.
                            } else if s.compact || s.inner < 820. {
                                25.
                            } else {
                                30.
                            }))
                            .line_height(px(if stack || s.compact { 27. } else { 34. }))
                            .truncate()
                            .child(project_name),
                    )
                    .child(
                        line()
                            .id("manage-directory")
                            .control(c.language.ui("library.open_project_folder"), c)
                            .gap(px(7.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(sub)
                            .hover(|d| d.underline())
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.menu_open_directory(path.clone())
                            }))
                            .child(mark(Icon::FolderOpen, 15., sub))
                            .child(div().truncate().child(m.project_path.clone())),
                    ),
            );
        let probe = MenuProbe::new("manage-unity-trigger");
        let version = m
            .load
            .data()
            .map(|d| d.details.unity_str.clone())
            .unwrap_or_else(|| c.language.ui("common.loading").into());
        let selector = c
            .button("choose-unity", version, None, Tone::Solid, s.control)
            .when(s.inner < 360., |b| b.px(px(8.)))
            .bg(c.field)
            .text_size(px(13.))
            .gap(px(12.))
            .child(mark(Icon::ChevronDown, 13., c.sub))
            .when(!m.is_loading(), |d| {
                d.on_click(probe.click(&cx.entity().downgrade(), |m, b, cx| {
                    m.unity_menu_below = b.map(|mut b| {
                        b.size.width = px(237.);
                        b
                    });
                    cx.notify();
                }))
            });
        let actions = line()
            .gap(px(10.))
            .flex_shrink_0()
            .child(probe.wrap(selector))
            .when_some(p, |d, p| {
                d.child(
                    self.launch(p, c, s.control, true, cx)
                        .when(s.inner < 360., |b| {
                            b.px(px(5.)).gap(px(4.)).text_size(px(13.))
                        }),
                )
            });
        div()
            .relative()
            .overflow_hidden()
            .w_full()
            .flex_shrink_0()
            .mt(px(12.))
            .rounded(px(14.))
            .h(px(h))
            .bg(c.card)
            .when(covered, |d| {
                d.child(self.artwork(p.unwrap(), h, true).absolute().inset_0())
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(14.))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgba(0x0b0e2100), 0.),
                                linear_color_stop(rgba(0x0b0e2166), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(14.))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(rgba(0x0c1126e8), 0.),
                                linear_color_stop(rgba(0x0c112600), 0.6),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(14.))
                            .bg(linear_gradient(
                                270.,
                                linear_color_stop(rgba(0x0c11268a), 0.),
                                linear_color_stop(rgba(0x0c112600), 0.4),
                            )),
                    )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .size_full()
                    .gap(px(12.))
                    .px(px(if stack {
                        12.
                    } else if s.compact || s.inner < 900. {
                        18.
                    } else {
                        24.
                    }))
                    .when(stack, |d| d.flex_col().py(px(12.)))
                    .when(!stack, |d| d.items_center())
                    .child(name)
                    .child(actions),
            )
    }
}
