// SPDX-License-Identifier: MPL-2.0

//! Browse registered package folders and jump to the corresponding project.
//! Opening a project never installs anything without Manage's change review.

mod dialogs;
mod menu;
#[cfg(test)]
mod tests;

use super::*;
use crate::packages::{
    TabLoad,
    local::{self, Row},
    user_packages::{display_name, version_string},
};
use alcom_core::operations::packages::TauriUserPackage;
use gpui::{MouseButton, rgb};
use resources::{column, line};
use style::{Tone, mark};

fn eligible_projects(state: &ProjectListState) -> Vec<&TauriProject> {
    let ProjectListState::Loaded(projects) = state else {
        return Vec::new();
    };
    projects
        .projects()
        .iter()
        .filter(|p| {
            p.is_exists() && p.is_valid() && PackageAction::for_project(p) == PackageAction::Manage
        })
        .collect()
}

fn local_icon(pkg: &TauriUserPackage, c: Palette, size: f32) -> Div {
    let name = format!("{} {}", pkg.package.name, display_name(pkg)).to_lowercase();
    let contains = |terms: &[&str]| terms.iter().any(|term| name.contains(term));
    let (icon, dark, light) = if contains(&["light", "probe"]) {
        (Icon::Sun, 0x90b5ff, 0x385fd7)
    } else if contains(&["palette", "shader", "material", "swatch"]) {
        (Icon::Palette, 0xff95a4, 0xb93650)
    } else if contains(&["outfit", "avatar", "preset"]) {
        (Icon::Layers, 0xc1a0ff, 0x7645c9)
    } else if contains(&["effect", "particle", "vfx"]) {
        (Icon::Sparkles, 0x62ddc6, 0x007875)
    } else if contains(&["tool", "util", "editor"]) {
        (Icon::Wrench, 0xffca7a, 0x985600)
    } else {
        (Icon::Box, 0x90b5ff, 0x385fd7)
    };
    let ink = rgb(if c.base.r < 0.5 { dark } else { light });
    line()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(if size > 36. { 11. } else { 9. }))
        .bg(ink.opacity(0.12))
        .child(mark(icon, size * 0.5, ink))
}

fn code(text: impl Into<SharedString>, c: Palette) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_family(crate::i18n::RichStyle::default().mono_family)
        .text_size(px(12.))
        .text_color(c.sub)
        .child(text.into())
}

impl ProjectsView {
    pub(in crate::projects_view) fn local_body(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let projects = eligible_projects(&self.state);
        self.packages
            .as_mut()
            .unwrap()
            .poll_local(&projects, matches!(self.state, ProjectListState::Loaded(_)));
        let screen = self.packages.as_ref().unwrap();
        let loaded = screen.user_packages_load_state();
        let empty = loaded.data().is_some_and(Vec::is_empty);
        let narrow = s.pad <= 15. || s.inner < 700.;
        let mobile = s.inner < 550.;
        let mut body = column().flex_1().min_h_0().text_color(c.text).child(
            line()
                .h(px(s.control))
                .flex_shrink_0()
                .justify_between()
                .gap(px(6.))
                .mb(px(if narrow {
                    16.
                } else if s.compact {
                    19.
                } else {
                    24.
                }))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(if s.inner < 365. {
                            21.
                        } else if narrow {
                            25.
                        } else if s.compact {
                            26.
                        } else {
                            30.
                        }))
                        .child(c.language.ui("common.user_packages")),
                )
                .when(!empty, |d| d.child(self.add_packages_button(c, s, cx))),
        );
        if empty {
            return body.child(
                column()
                    .bg(c.card)
                    .border_1()
                    .border_color(c.border)
                    .rounded(px(12.))
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .h(px(340.))
                    .px(px(16.))
                    .text_center()
                    .child(mark(Icon::FolderSearch, 34., c.sub))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child(c.language.ui("local.no_user_packages")),
                    )
                    .child(
                        div().text_color(c.sub).text_size(px(14.)).child(
                            c.language
                                .ui("local.add_local_package_folder_make_available"),
                        ),
                    )
                    .child(self.add_packages_button(c, s, cx).mt(px(10.))),
            );
        }
        let rows = screen.local_results(&projects);
        let shown = !screen.local_hidden();
        let pending = screen.local.checking()
            || matches!(
                self.state,
                ProjectListState::Loading | ProjectListState::NotLoaded
            );
        let skipped = screen.local.skipped();
        let heading = line()
            .flex_shrink_0()
            .justify_between()
            .h(px(if mobile || s.compact { 21. } else { 24. }))
            .mb(px(if s.compact { 8. } else { 12. }))
            .child(
                div()
                    .text_size(px(if mobile || s.compact { 17. } else { 19. }))
                    .font_weight(FontWeight::BOLD)
                    .child(c.language.ui("local.local_folders")),
            )
            .child(
                line()
                    .id("show-local-packages")
                    .control(c.language.ui("local.show_in_manage"), c)
                    .role(gpui::Role::Switch)
                    .aria_toggled(shown.into())
                    .when(screen.local.saving_visibility(), |d| {
                        d.unavailable(c.language)
                    })
                    .text_size(px(if mobile { 12. } else { 13. }))
                    .text_color(c.sub)
                    .font_weight(FontWeight::MEDIUM)
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(c.language.ui("local.show_in_manage"))
                    .child(resources::switch(c, shown))
                    .when(screen.local.saving_visibility(), |d| d.opacity(0.6))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.packages.as_mut().unwrap().toggle_local();
                        cx.notify();
                    })),
            );
        body = body.child(self.resource_toolbar(rows.counts, c, s, window, cx));
        let mut scroll = column()
            .id("local-folders")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_controls(&screen.local.scroll)
            .pt(px(if s.compact {
                18.
            } else if mobile {
                20.
            } else {
                28.
            }))
            .pb(px(s.pad))
            .child(heading);
        let notice = |message: String| {
            div()
                .mb(px(12.))
                .text_color(c.sub)
                .text_size(px(13.))
                .child(message)
        };
        if !shown {
            scroll = scroll.child(notice(c.language.ui("local.visibility_hint").into()));
        }
        if matches!(self.state, ProjectListState::Failed(_)) {
            scroll = scroll.child(notice(c.language.ui("local.usage_error").into()));
        } else if skipped > 0 {
            scroll = scroll.child(notice(c.language.quantity("local.skipped", skipped)));
        }
        let mut card = column()
            .border_1()
            .border_color(c.border)
            .rounded(px(12.))
            .bg(c.card)
            .flex_shrink_0()
            .overflow_hidden();
        if rows.rows.is_empty() {
            let retry = matches!(loaded, TabLoad::Failed(_));
            let (title, description, action) = match loaded {
                TabLoad::Failed(err) => (
                    c.language.ui("local.couldnt_load_user_packages"),
                    err.as_str(),
                    c.language.ui("common.retry"),
                ),
                TabLoad::NotLoaded | TabLoad::Loading => {
                    (c.language.ui("local.loading_user_packages"), "", "")
                }
                _ if pending => (c.language.ui("local.checking_projects"), "", ""),
                _ => (
                    c.language.ui("local.no_matching_packages"),
                    c.language.ui("local.try_different_name_folder_package_id"),
                    c.language.ui("common.clear_filters"),
                ),
            };
            card = card.child(
                column()
                    .items_center()
                    .gap(px(10.))
                    .py(px(44.))
                    .px(px(16.))
                    .text_size(px(14.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(!description.is_empty(), |d| {
                        d.child(div().text_color(c.sub).child(description.to_owned()))
                    })
                    .when(!action.is_empty(), |d| {
                        d.child(
                            c.button(
                                "reset-local",
                                action,
                                Some(if retry { Icon::RefreshCw } else { Icon::X }),
                                Tone::Solid,
                                s.control,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let screen = this.packages.as_mut().unwrap();
                                    if retry {
                                        screen.load_user_packages();
                                    } else {
                                        screen.set_search(String::new());
                                        screen.local.filter = local::Filter::All;
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            );
        } else {
            for (index, row) in rows.rows.iter().enumerate() {
                card = card.child(self.local_row(
                    row,
                    (index == 0, index + 1 == rows.rows.len()),
                    pending,
                    c,
                    s,
                    cx,
                ));
            }
        }
        if !pending && !screen.local_busy() && screen.local.reveal.is_some() {
            let found = rows
                .rows
                .iter()
                .any(|r| Some(&r.folder.path) == screen.local.expanded.as_ref());
            if let Some(anchor) = self.packages.as_mut().unwrap().local.reveal.take()
                && found
            {
                anchor.scroll_to(window, cx);
                window.request_animation_frame();
            }
        }
        body.child(scroll.child(card))
    }

    fn add_packages_button(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.packages.as_ref().unwrap().local_busy();
        c.button(
            "add-local-folders",
            c.language.ui("local.add_packages"),
            Some(Icon::FolderPlus),
            Tone::Primary,
            s.control,
        )
        .when(s.inner < 700., |b| b.px(px(10.)).text_size(px(13.)))
        .when(s.inner < 365., |b| b.px(px(7.)).text_size(px(12.)))
        .when(busy, |b| b.opacity(0.5).unavailable(c.language))
        .when(!busy, |b| {
            b.on_click(cx.listener(|this, _, _, cx| {
                this.packages.as_mut().unwrap().start_add_user_packages();
                cx.notify();
            }))
        })
    }

    fn local_row(
        &self,
        row: &Row<'_>,
        edges: (bool, bool),
        pending: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (first, last) = edges;
        let state = &self.packages.as_ref().unwrap().local;
        let pkg = row.folder;
        let open = state.expanded.as_ref() == Some(&pkg.path);
        let narrow = s.inner <= 790.;
        let mobile = s.inner < 550.;
        let tiny = s.inner <= 365.;
        let edge = if tiny {
            10.
        } else if s.compact || narrow {
            13.
        } else {
            18.
        };
        let gap = if narrow {
            9.
        } else if s.compact {
            11.
        } else {
            14.
        };
        let icon_size = if narrow {
            36.
        } else if s.compact {
            33.
        } else {
            42.
        };
        let ink = if open { c.accent } else { c.sub };
        let count = row.installed.len();
        let usage = if pending {
            c.language.ui("common.checking").into()
        } else {
            match count {
                0 if !state.usage_known() => c.language.ui("common.unknown").to_owned(),
                0 => c.language.ui("library.unused").to_owned(),

                n => c.language.quantity("local.projects", n),
            }
        };
        let usage = line()
            .flex_shrink_0()
            .gap(px(if mobile { 5. } else { 7. }))
            .text_size(px(if mobile { 12. } else { 13. }))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .when(!mobile, |d| {
                d.justify_end()
                    .h(px(23.))
                    .w(px(if narrow { 102. } else { 110. }))
                    .border_r_1()
                    .border_color(c.border)
                    .pr(px(if narrow { 12. } else { 18. }))
                    .mr(px(if narrow { 3. } else { 6. }))
            })
            .child(usage)
            .child(mark(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                15.,
                ink,
            ));
        let version = code(row.version.clone(), c)
            .rounded(px(5.))
            .bg(c.soft)
            .px(px(7.))
            .py(px(2.))
            .text_size(px(if s.inner <= 670. { 11. } else { 12. }));
        let meta = line()
            .gap(px(gap))
            .flex_shrink_0()
            .child(
                line()
                    .when(!mobile, |d| d.w(px(if narrow { 100. } else { 112. })))
                    .when(mobile, |d| d.max_w(px(130.)))
                    .child(version),
            )
            .child(usage);
        let name = column()
            .flex_1()
            .gap(px(if s.compact { 0. } else { 2. }))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .group_hover("package-summary", move |d| d.text_color(c.accent))
                    .text_size(px(if s.compact || s.inner <= 670. {
                        14.
                    } else {
                        15.
                    }))
                    .child(display_name(pkg).to_owned()),
            )
            .child(
                div()
                    .text_color(c.sub)
                    .text_size(px(if s.inner <= 670. {
                        11.5
                    } else if s.compact {
                        12.
                    } else {
                        13.
                    }))
                    .when(!open, |d| d.truncate())
                    .child(pkg.path.clone()),
            );
        let content = if mobile {
            name.child(meta)
        } else {
            line().gap(px(gap)).flex_1().child(name).child(meta)
        };
        let path = pkg.path.clone();
        let summary = line()
            .id("local-summary")
            .control(display_name(pkg).to_owned(), c)
            .aria_expanded(open)
            .group("package-summary")
            .cursor_pointer()
            .flex_1()
            .gap(px(gap))
            .when(mobile, |d| d.items_start())
            .py(px(if s.compact { 8. } else { 12. }))
            .min_h(px(if mobile {
                if s.compact { 79. } else { 89. }
            } else if s.compact {
                58.
            } else {
                82.
            }))
            .when(!tiny, |d| d.child(local_icon(pkg, c, icon_size)))
            .child(content)
            .when(open, |d| d.anchor_scroll(state.reveal.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                let screen = this.packages.as_mut().unwrap();
                screen.local.expanded = (!open).then(|| path.clone());
                cx.notify();
            }));
        let right = pkg.path.clone();
        let folder = pkg.path.clone();
        let menu = pkg.path.clone();
        let bar = line()
            .id("local-row")
            .gap(px(if narrow { 1. } else { 4. }))
            .pl(px(edge))
            .pr(px(if narrow { 6. } else { 11. }))
            .when(first, |d| d.rounded_t(px(11.)))
            .when(last && !open, |d| d.rounded_b(px(11.)))
            .hover(move |d| d.bg(c.hover.opacity(0.5)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, w, cx| {
                    this.open_local_menu(&right, e.position, false, w, cx);
                }),
            )
            .child(summary)
            .when(!mobile, |d| {
                d.child(
                    c.button(
                        "open-local-folder",
                        "",
                        Some(Icon::FolderOpen),
                        Tone::Bare,
                        s.control,
                    )
                    .aria_label(c.language.ui("local.open_package_folder"))
                    .on_click(
                        cx.listener(move |this, _, _, _| this.menu_open_directory(folder.clone())),
                    ),
                )
            })
            .child(
                c.button(
                    "local-actions",
                    "",
                    Some(Icon::Ellipsis),
                    Tone::Bare,
                    s.control,
                )
                .aria_label(c.language.ui("packages.package_actions"))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, w, cx| {
                    this.open_local_menu(&menu, e.position(), false, w, cx)
                })),
            );
        let mut item = column()
            .flex_shrink_0()
            .when(!first, |d| d.border_t_1().border_color(c.border))
            .when(first, |d| d.rounded_t(px(11.)))
            .when(last, |d| d.rounded_b(px(11.)))
            .child(bar);
        if open {
            let inset = if narrow { edge } else { edge + icon_size + gap };
            item = item
                .bg(c.accent.opacity(0.05))
                .child(self.local_details(row, c, s, cx).ml(px(inset)).mr(px(edge)))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(if first { 5. } else { 0. }))
                        .bottom(px(if last { 5. } else { 0. }))
                        .w(px(3.))
                        .bg(c.accent),
                );
        }
        div()
            .id(SharedString::from(pkg.path.clone()))
            .flex_shrink_0()
            .child(item)
    }
    fn local_details(&self, row: &Row<'_>, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let pkg = row.folder;
        let id = pkg.package.name.clone();
        let path = pkg.path.clone();
        let mobile = s.inner < 550.;
        let labels = column()
            .when(!mobile, |d| d.flex_1())
            .gap(px(2.))
            .child(
                line()
                    .gap(px(7.))
                    .text_size(px(12.5))
                    .text_color(c.sub)
                    .child(c.language.ui("common.package_id"))
                    .child(code(id.clone(), c).text_color(c.text))
                    .child(
                        c.button("local-copy-id", "", Some(Icon::Copy), Tone::Bare, 25.)
                            .aria_label(c.language.ui("local.copy_package_id"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_local(
                                    id.clone(),
                                    c.language.ui("common.package_id_copied"),
                                    cx,
                                )
                            })),
                    ),
            )
            .when_some(pkg.package.description.clone(), |d, text| {
                d.child(
                    div()
                        .text_color(c.sub)
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .child(text),
                )
            });
        let intro = if mobile {
            column().gap(px(8.))
        } else {
            line().gap(px(12.)).justify_between()
        };
        let intro = intro.child(labels).when(!row.available.is_empty(), |d| {
            d.child(
                line().flex_shrink_0().child(
                    c.button(
                        "choose-local-project",
                        c.language.ui("local.add_to_project"),
                        Some(Icon::Plus),
                        Tone::Active,
                        32.,
                    )
                    .text_size(px(12.5))
                    .px(px(11.))
                    .on_click(cx.listener(
                        move |this, e: &gpui::ClickEvent, w, cx| {
                            this.open_local_menu(&path, e.position(), true, w, cx)
                        },
                    )),
                ),
            )
        });
        let mut details = column()
            .pt(px(if s.compact { 8. } else { 14. }))
            .pb(px(if s.compact { 11. } else { 16. }))
            .border_t_1()
            .border_color(c.accent.opacity(0.24))
            .child(intro);
        if !row.installed.is_empty() {
            if row.ambiguous {
                let note = c.language.ui("local.multiple_paths");
                details = details.child(
                    div()
                        .mt(px(10.))
                        .text_color(c.sub)
                        .text_size(px(13.))
                        .child(note),
                );
            }
            let mut list = column()
                .mt(px(if s.compact { 10. } else { 14. }))
                .rounded(px(9.))
                .bg(c.field)
                .border_1()
                .border_color(c.border)
                .overflow_hidden();
            for (i, (p, version)) in row.installed.iter().enumerate() {
                let (glyph, kind) = self.kind(p);
                let project = p.path().to_owned();
                let source = pkg.path.clone();
                let title = div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .child(collection::title(p).to_owned());
                let number = code(version.clone(), c);
                let info = if mobile {
                    column()
                        .flex_1()
                        .child(title)
                        .child(number.text_size(px(11.)))
                } else {
                    line()
                        .flex_1()
                        .gap(px(13.))
                        .child(title.flex_1())
                        .when(s.inner > 670., |d| {
                            d.child(
                                line()
                                    .gap(px(7.))
                                    .w(gpui::relative(0.20))
                                    .child(mark(glyph, 15., c.sub))
                                    .child(kind),
                            )
                        })
                        .child(if s.inner <= 670. {
                            number.max_w(px(108.))
                        } else {
                            number.w(gpui::relative(0.19))
                        })
                };
                let (width, height) = if mobile {
                    (44., 33.)
                } else if s.compact {
                    (37., 26.)
                } else {
                    (47., 33.)
                };
                list = list.child(
                    line()
                        .id(("local-project", i))
                        .control(
                            c.language.message(
                                "local.manage_named",
                                crate::i18n::Values::new()
                                    .var("name", (collection::title(p)).to_string()),
                            ),
                            c,
                        )
                        .flex_shrink_0()
                        .cursor_pointer()
                        .gap(px(if s.inner <= 790. { 10. } else { 13. }))
                        .px(px(if s.inner <= 790. { 11. } else { 14. }))
                        .h(px(if mobile {
                            58.
                        } else if s.compact {
                            39.
                        } else {
                            54.
                        }))
                        .text_size(px(13.))
                        .text_color(c.sub)
                        .when(i > 0, |d| d.border_t_1().border_color(c.border))
                        .hover(move |d| d.bg(c.wash).text_color(c.accent))
                        .child(
                            div()
                                .rounded(px(7.))
                                .overflow_hidden()
                                .w(px(width))
                                .flex_shrink_0()
                                .child(self.artwork(p, height, false)),
                        )
                        .child(info)
                        .child(
                            line()
                                .flex_shrink_0()
                                .justify_end()
                                .text_size(px(12.5))
                                .gap(px(7.))
                                .when(!mobile, |d| {
                                    d.w(px(if s.inner <= 670. { 74. } else { 82. }))
                                })
                                .when(s.inner > 365., |d| d.child(c.language.ui("common.manage")))
                                .child(mark(Icon::ArrowRight, 15., c.sub)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manage_local(&source, project.clone(), false, cx);
                        })),
                );
            }
            details = details.child(list);
        }
        details
    }

    fn manage_local(
        &mut self,
        folder: &str,
        project: String,
        install: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(screen) = self.packages.as_ref() else {
            return;
        };
        if screen.local.saving_visibility() {
            return;
        }
        let projects = eligible_projects(&self.state);
        let results = screen.local_results(&projects);
        let Some(row) = results.rows.into_iter().find(|r| r.folder.path == folder) else {
            return;
        };
        if install && !row.available.iter().any(|p| p.path() == project) {
            return;
        }
        if !install && !row.installed.iter().any(|(p, _)| p.path() == project) {
            return;
        }
        let id = row.folder.package.name.clone();
        let selected = install.then(|| TauriUserPackage {
            path: folder.to_owned(),
            package: row.folder.package.clone(),
        });
        // Folder manifests are read fresh. Manage can still have a previous
        // version cached after the author has changed a local package.
        if let Some(selected) = &selected
            && self
                .env
                .packages
                .get()
                .is_some_and(|cache| selected.find_in(cache.collection()).is_none())
        {
            self.env.packages.clear_cache();
        }
        self.library.return_folder = Some(folder.to_owned());
        self.open_manage(project, cx);
        let manage = self.manage.as_mut().unwrap();
        manage.search = id.clone();
        manage.workspace.expanded = Some(id);
        manage.workspace.pending_local = selected;
    }

    fn copy_local(&mut self, text: String, message: &'static str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.push_toast(ToastKind::Success, message, cx);
    }
}
