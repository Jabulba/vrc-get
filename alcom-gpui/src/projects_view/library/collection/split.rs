// SPDX-License-Identifier: MPL-2.0

use super::*;

const STRIP_MAX_WIDTH: f32 = 696.;
const ITEM_WIDTH: f32 = 202.;
const GAP: f32 = 4.;
const STRIDE: f32 = ITEM_WIDTH + GAP;

impl Library {
    pub(in crate::projects_view::library) fn reveal_project(&self, index: usize, s: Size) {
        if s.inner > STRIP_MAX_WIDTH {
            self.scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
        } else {
            let left = index as f32 * STRIDE;
            let offset = f32::from(-self.strip_scroll.offset().x);
            let right = left + ITEM_WIDTH;
            let next = offset.max(right - s.inner).min(left);
            self.strip_scroll.set_offset(gpui::point(px(-next), px(0.)));
        }
    }
}

impl ProjectsView {
    pub(super) fn split(
        &self,
        order: Rc<[usize]>,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(current) = self.current_project(&order) else {
            return div();
        };
        let horizontal = s.inner <= STRIP_MAX_WIDTH;
        if self.library.split_horizontal.replace(horizontal) != horizontal
            && let Some(index) = self.selected_position(&order)
        {
            self.library.reveal_project(index, s);
        }
        let (width, gap) = if horizontal {
            (s.inner, 12.)
        } else if s.inner <= 795. {
            (210., 12.)
        } else if s.inner <= 930. {
            (223., 16.)
        } else {
            ((s.inner * 0.28).max(228.), s.pad.min(28.))
        };
        let picker = div()
            .id("split-picker")
            .flex()
            .min_h_0()
            .flex_shrink_0()
            .w(px(width))
            .when_some(self.library.list_focus.as_ref(), |d, focus| {
                d.track_focus(&focus.clone().tab_stop(true))
                    .role(gpui::Role::ListBox)
                    .aria_label(c.language.ui("common.projects"))
                    .aria_value(title(current).to_owned())
                    .aria_description(c.language.ui("library.use_arrow_keys_home_end_select"))
                    .keyboard_outline(c.accent)
            })
            .on_key_down(cx.listener({
                let path = current.path().to_owned();
                move |v, e, w, cx| v.project_key(&path, e, w, cx)
            }));
        // GPUI's uniform_list scrolls vertically. On narrow windows keep the
        // full strip width for scrolling and build just the visible buttons.
        let picker = if horizontal {
            let total = order.len() as f32 * STRIDE - GAP;
            let offset =
                f32::from(-self.library.strip_scroll.offset().x).clamp(0., (total - width).max(0.));
            let start = (offset / STRIDE).floor() as usize;
            let end = (((offset + width) / STRIDE).ceil() as usize).min(order.len());
            let projects = self.library_source();
            picker
                .overflow_x_scroll()
                .pb(px(GAP))
                .track_scroll(&self.library.strip_scroll)
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .w(px(total))
                        .pl(px(start as f32 * STRIDE))
                        .gap(px(GAP))
                        .children(order[start..end].iter().map(|&i| {
                            let project = &projects[i];
                            self.browser_item(project, project.path() == current.path(), c, s, cx)
                        })),
                )
        } else {
            let selected = current.path().to_owned();
            let rows = gpui::uniform_list(
                "split-projects",
                order.len(),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let projects = this.library_source();
                    range
                        .map(|i| {
                            let project = &projects[order[i]];
                            div().w_full().pb(px(GAP)).child(this.browser_item(
                                project,
                                project.path() == selected,
                                c,
                                s,
                                cx,
                            ))
                        })
                        .collect()
                }),
            )
            .size_full()
            .track_scroll(&self.library.scroll);
            picker
                .h_full()
                .border_r_1()
                .border_color(c.border)
                .pr(px(if s.inner < 980. { 10. } else { 14. }))
                .child(rows)
        };
        let detail_width = if horizontal {
            s.inner
        } else {
            s.inner - width - gap
        };
        let detail = div()
            .id("project-detail")
            .min_w_0()
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .pb(px(s.pad))
            .overflow_y_scroll()
            .scroll_controls(&self.library.detail_scroll)
            .child(self.detail(current, detail_width, c, s, cx));
        div()
            .flex()
            .size_full()
            .gap(px(gap))
            .min_w_0()
            .when(horizontal, |d| d.flex_col())
            .child(picker)
            .child(detail)
    }

    fn browser_item(
        &self,
        p: &TauriProject,
        active: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = p.path().to_owned();
        let tight = s.inner < 980.;
        let (w, h) = if s.inner <= 795. {
            (34., 36.)
        } else if s.compact {
            (38., 36.)
        } else if tight {
            (44., 42.)
        } else {
            (52., 48.)
        };
        let subtitle = if let Some(problem) = unavailable(p, c.language) {
            problem.to_owned()
        } else {
            format!("{} · {}", self.kind(p).1, self.modified(p))
        };
        self.project_container(p, cx)
            .items_center()
            .role(gpui::Role::ListBoxOption)
            .aria_selected(active)
            .cursor_pointer()
            .rounded(px(10.))
            .when(s.inner <= STRIP_MAX_WIDTH, |d| d.w(px(ITEM_WIDTH)))
            .p(px(if s.compact {
                6.
            } else if tight {
                8.
            } else {
                10.
            }))
            .gap(px(if tight || s.compact { 8. } else { 11. }))
            .border_1()
            .border_color(rgba(0))
            .when(active, |d| {
                d.border_color(c.tint).bg(c.wash).text_color(c.accent)
            })
            .when(!active, |d| d.hover(move |d| d.bg(c.soft)))
            .on_click(
                cx.listener(move |this, _, window, cx| this.inspect(path.clone(), window, cx)),
            )
            .child(self.artwork(p, h, false).w(px(w)).rounded(px(8.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if s.compact { 1. } else { 3. }))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if s.compact { 13. } else { 14. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title(p).to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(c.sub)
                            .text_size(px(if tight || s.compact { 11.5 } else { 12.5 }))
                            .child(subtitle),
                    ),
            )
            .when(p.favorite(), |d| d.child(favorite_icon(true, c.sub, 14.)))
    }

    fn detail(
        &self,
        p: &TauriProject,
        width: f32,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let height = if s.compact {
            (width * 0.24).clamp(142., 207.)
        } else if self.library.prefs.hide_covers {
            165.
        } else {
            (width * 0.34).clamp(180., 300.)
        };
        let photo = div()
            .relative()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .rounded(px(15.))
            .child(self.artwork(p, height, true))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(15.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x08091300), 0.3),
                        linear_color_stop(rgba(0x080913da), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(20.))
                    .left(px(24.))
                    .right(px(24.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(7.))
                    .child(self.kind_badge(p))
                    .child(
                        div()
                            .truncate()
                            .max_w_full()
                            .text_color(rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .text_size(px((width * 0.05).clamp(27., 39.)))
                            .line_height(px((width * 0.06).clamp(32., 47.)))
                            .child(title(p).to_owned()),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(18.))
                    .right(px(18.))
                    .child(self.star(p, c, true, 36., cx)),
            );
        let small = width < 460.;
        let actions = div()
            .flex()
            .items_center()
            .gap(px(if small { 6. } else { 10. }))
            .mt(px(if s.compact { 14. } else { 20. }))
            .child(self.launch(p, c, s.control, true, cx))
            .child(self.manage_button(p, c, s.control, !small, cx))
            .when(width >= 355., |d| {
                d.child(self.backup_action(p, c, s.control, Tone::Solid, !small, cx))
            })
            .child(div().flex_1())
            .child(self.more(p, c, cx));
        let facts = div()
            .flex()
            .items_center()
            .mt(px(if s.compact { 14. } else { 21. }))
            .mb(px(4.))
            .py(px(if s.compact { 10. } else { 15. }))
            .line_height(px(19.5))
            .rounded(px(10.))
            .bg(c.nav)
            .border_1()
            .border_color(c.border)
            .children(
                [
                    (
                        Icon::Box,
                        c.language.ui("common.unity_editor"),
                        p.unity().to_owned(),
                    ),
                    (
                        Icon::Clock3,
                        c.language.ui("library.modified"),
                        self.modified(p),
                    ),
                    (
                        Icon::CalendarDays,
                        c.language.ui("common.added"),
                        listing::day_string(p.created_at()),
                    ),
                ]
                .into_iter()
                .enumerate()
                .map(|(index, (icon, label, value))| {
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(4.))
                        .px(px(if small { 7. } else { 18. }))
                        .when(index != 0, |d| d.border_l_1().border_color(c.border))
                        .text_size(px(if small { 11.5 } else { 12.8 }))
                        .child(metadata(icon, c.sub, label))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(if small { 12. } else { 14.5 }))
                                .child(value),
                        )
                }),
            );
        let disabled = unavailable(p, c.language).is_some() || self.loading();
        let path = p.path().to_owned();
        let folder = c
            .button(
                "open-directory",
                "",
                Some(Icon::FolderOpen),
                Tone::Bare,
                s.control,
            )
            .aria_label(c.language.ui("library.open_project_folder"))
            .when(!p.is_exists(), |d| d.unavailable(c.language).opacity(0.5))
            .when(p.is_exists(), |d| {
                d.on_click(cx.listener(move |this, _, _, _| this.menu_open_directory(path.clone())))
            });
        let path = p.path().to_owned();
        let launch = c
            .button(
                "options",
                "",
                Some(Icon::SlidersHorizontal),
                Tone::Bare,
                s.control,
            )
            .aria_label(c.language.ui("common.launch_options"))
            .when(disabled, |d| d.unavailable(c.language).opacity(0.5))
            .when(!disabled, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.open_launch_options_dialog(path.clone(), cx)
                }))
            });
        let warning = unavailable(p, c.language).or_else(|| match PackageAction::for_project(p) {
            PackageAction::Manage => None,
            PackageAction::Migrate => Some(c.language.ui("library.legacy_sdk")),
            PackageAction::Sdk2 => Some(c.language.ui("library.upgrade_sdk2")),
            PackageAction::Upm => Some(c.language.ui("library.unsupported_upm")),
            PackageAction::UnityTooOld => Some(c.language.ui("library.old_unity")),
        });
        let setting = |icon, label: &'static str, value: String, button: Stateful<Div>| {
            div()
                .flex()
                .w_full()
                .items_center()
                .gap(px(14.))
                .h(px(if s.compact { 60. } else { 74. }))
                .when(!matches!(icon, Icon::Settings2), |d| {
                    d.border_b_1().border_color(c.border)
                })
                .child(
                    div()
                        .flex()
                        .w(px(32.))
                        .justify_center()
                        .child(mark(icon, 19., c.sub)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(
                            div()
                                .truncate()
                                .text_color(c.sub)
                                .text_size(px(12.5))
                                .child(value),
                        ),
                )
                .child(button)
        };
        let path = p.path().to_owned();
        div()
            .flex()
            .flex_col()
            .w_full()
            .flex_shrink_0()
            .child(photo)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(2.))
                    .child(actions)
                    .when_some(warning, |d, text| {
                        d.child(div().mt(px(12.)).text_color(c.warning).child(text))
                    })
                    .child(facts)
                    .when(warning.is_none(), |d| {
                        d.child(setting(
                            Icon::Package,
                            c.language.ui("common.packages"),
                            self.library.details.packages_label(c.language),
                            c.button(
                                "review-packages",
                                if self.library.details.updates.is_some_and(|n| n > 0) {
                                    c.language.ui("library.review_updates")
                                } else {
                                    c.language.ui("common.review_packages")
                                },
                                Some(Icon::ArrowUp),
                                Tone::Active,
                                s.control,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let updates =
                                        this.library.details.updates.is_some_and(|n| n > 0);
                                    this.open_manage(path.clone(), cx);
                                    if updates && let Some(m) = this.manage.as_mut() {
                                        m.change_package_tab(
                                            crate::manage::workspace::Tab::Updates,
                                        );
                                    }
                                },
                            )),
                        ))
                    })
                    .child(setting(
                        Icon::Folder,
                        c.language.ui("common.project_folder"),
                        p.path().to_owned(),
                        folder,
                    ))
                    .child(setting(
                        Icon::Settings2,
                        c.language.ui("common.launch_options"),
                        self.library.details.arguments_label(c.language).to_owned(),
                        launch,
                    )),
            )
    }
}
