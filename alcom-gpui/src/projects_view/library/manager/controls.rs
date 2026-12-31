// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::manage::workspace::{FilterChange, Plans};
use gpui::{Anchor, AnchoredPositionMode, anchored, deferred, point};

impl ProjectsView {
    pub(super) fn package_heading(
        &self,
        results: &Results,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = self.manage.as_ref().unwrap();
        let scope = Scope::new(m, results);
        let summary = scope.summary();
        let beta = summary.beta;
        let tight = s.inner < 540.;
        let narrow = s.inner < 350.;
        let mut heading = line()
            .w_full()
            .flex_shrink_0()
            .gap(px(5.))
            .mt(px(if s.compact { 14. } else { 20. }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if tight { 18. } else { 21. }))
                    .line_height(px(26.))
                    .child(c.language.ui("common.packages")),
            )
            .child(
                c.button(
                    "refresh-package-list",
                    "",
                    Some(if m.background_loading || m.fetching {
                        Icon::LoaderCircle
                    } else {
                        Icon::RefreshCw
                    }),
                    Tone::Bare,
                    30.,
                )
                .aria_label(c.language.ui("packages.refresh_packages"))
                .when(m.is_loading(), |d| d.opacity(0.45))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(m) = this.manage.as_mut() {
                        m.refresh_catalog(cx);
                    }
                })),
            );
        if scope.selected {
            let hidden = results.selected - results.marked;
            let mut label = c.language.message(
                "packages.selected",
                Values::new().var("count", results.selected.to_string()),
            );
            if hidden > 0 {
                label.push_str(&c.language.message(
                    "packages.hidden",
                    Values::new().var("hidden", hidden.to_string()),
                ));
            }
            heading = heading.child(
                line()
                    .gap(px(6.))
                    .text_color(c.accent)
                    .text_size(px(13.))
                    .child(div().truncate().child(label))
                    .child(
                        c.button(
                            "clear-package-selection",
                            "",
                            Some(Icon::X),
                            Tone::Bare,
                            24.,
                        )
                        .aria_label(c.language.ui("packages.clear_package_selection"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(m) = this.manage.as_mut() {
                                m.selected.clear();
                                m.anchor = None;
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        let mut actions = line().gap(px(5.)).flex_shrink_0();
        let has_targets = summary.upgrades || summary.installs;
        if has_targets || !scope.selected {
            let label = c.language.ui(
                match (
                    summary.upgrades,
                    summary.installs,
                    scope.selected,
                    scope.searched,
                ) {
                    (true, true, ..) => "packages.install_upgrade",
                    (false, _, true, _) => "packages.install_selected",
                    (false, _, false, true) => "packages.install_matches",
                    (false, _, false, false) => "packages.install_all",
                    (true, _, true, _) => "packages.upgrade_selected",
                    (true, _, false, true) => "packages.upgrade_matches",
                    (true, _, false, false) => "packages.upgrade_all",
                },
            );
            actions = actions.child(
                c.button(
                    "review-packages-scope",
                    label,
                    (!narrow).then_some(if summary.installs {
                        Icon::Plus
                    } else {
                        Icon::ArrowUp
                    }),
                    Tone::Active,
                    s.control,
                )
                .pr(px(9.))
                .when(narrow, |d| {
                    d.flex_col().flex_1().h(px(49.)).gap(px(2.)).px(px(5.))
                })
                .child(
                    badge(
                        c.accent,
                        if beta {
                            c.language.ui("packages.includes_betas")
                        } else {
                            c.language.ui("packages.stable_only")
                        },
                    )
                    .bg(c.tint),
                )
                .when(m.is_loading() || !has_targets, |d| {
                    d.opacity(0.5).unavailable(c.language)
                })
                .when(has_targets, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = this.manage.as_mut() {
                            m.review_scope(beta, cx);
                        }
                    }))
                }),
            );
        }
        if summary.installed {
            actions = actions.child(self.package_actions(&scope, results.selected, c, s, cx));
        }
        if s.inner < 425. || (s.inner < 625. && scope.selected) {
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(5.))
                .child(heading)
                .child(actions)
        } else {
            heading.child(div().flex_1()).child(actions)
        }
    }

    pub(super) fn package_toolbar(
        &self,
        results: &Results,
        search: FocusHandle,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = self.manage.as_ref().unwrap();
        let tight = s.inner <= 800.;
        let stack = s.inner < 625.;
        let narrow = s.inner < 355.;
        let field = self.workspace_search(search, c, s, window, cx);
        let mut tabs = line()
            .h(px(s.control))
            .bg(c.field)
            .border_1()
            .border_color(c.border)
            .rounded(px(9.))
            .p(px(3.))
            .gap(px(2.))
            .flex_shrink_0();
        for (index, (label, tab)) in [
            (c.language.ui("common.all"), Tab::All),
            (c.language.ui("common.installed"), Tab::Installed),
            (c.language.ui("common.updates"), Tab::Updates),
        ]
        .into_iter()
        .enumerate()
        {
            let count = results.counts[index];
            let active = m.workspace.tab == tab;
            let updated = tab == Tab::Updates && count > 0;
            tabs = tabs.child(
                line()
                    .id(("package-tab", index))
                    .control(format!("{label} ({count})"), c)
                    .role(gpui::Role::Tab)
                    .aria_selected(active)
                    .gap(px(if narrow { 3. } else { 6. }))
                    .h_full()
                    .rounded(px(6.))
                    .px(px(if narrow {
                        4.
                    } else if tight {
                        7.
                    } else {
                        13.
                    }))
                    .text_size(px(if narrow { 12. } else { 13. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .text_color(if !active {
                        c.sub
                    } else if c.base.r > 0.5 {
                        c.accent
                    } else {
                        c.text
                    })
                    .when(active, |d| {
                        d.bg(if c.base.r > 0.5 { c.wash } else { c.hover })
                    })
                    .when(!active, |d| d.hover(move |d| d.bg(c.soft)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = this.manage.as_mut() {
                            m.change_package_tab(tab);
                            cx.notify();
                        }
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_color(if updated { c.accent } else { c.sub })
                            .text_size(px(11.))
                            .px(px(if tight { 3. } else { 5. }))
                            .rounded(px(5.))
                            .when(updated, |d| d.bg(c.tint))
                            .child(count.to_string()),
                    ),
            );
        }
        let options = line()
            .gap(px(if tight { 7. } else { 10. }))
            .flex_shrink_0()
            .child(self.package_filters(c, s, window, cx))
            .child(self.display_trigger(c, s, window, cx));
        let toolbar = line()
            .w_full()
            .flex_shrink_0()
            .gap(px(if tight { 7. } else { 10. }))
            .mt(px(if s.compact { 9. } else { 12. }))
            .mb(px(if s.compact { 12. } else { 16. }));
        if stack {
            toolbar
                .flex_col()
                .items_start()
                .child(line().w_full().gap(px(8.)).child(field).child(options))
                .child(tabs)
        } else {
            toolbar.child(field).child(tabs).child(options.ml_auto())
        }
    }

    fn package_actions(
        &self,
        scope: &Scope<'_>,
        selected: usize,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = self.manage.as_ref().unwrap();
        let summary = scope.summary();
        let only_actions = scope.selected && !summary.upgrades && !summary.installs;
        let open = m.workspace.bulk_menu.is_some();
        let button = c
            .button(
                "package-bulk-menu",
                if only_actions {
                    c.language.ui("common.actions")
                } else {
                    ""
                },
                Some(Icon::Ellipsis),
                if only_actions {
                    Tone::Active
                } else {
                    Tone::Bare
                },
                s.control,
            )
            .aria_label(c.language.ui("packages.package_actions"))
            .when(open, |d| d.bg(c.hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                    m.workspace.bulk_menu = if open {
                        None
                    } else {
                        let focus = cx.focus_handle();
                        focus.focus(window, cx);
                        Some(focus)
                    };
                    cx.notify();
                }
            }));
        let trigger = div().flex().flex_col().flex_shrink_0().child(button);
        let Some(focus) = &m.workspace.bulk_menu else {
            return trigger;
        };
        let title = if scope.selected {
            c.language.message(
                "packages.selected",
                Values::new().var("count", selected.to_string()),
            )
        } else if scope.searched {
            c.language.ui("packages.matching_packages").into()
        } else {
            c.language.ui("packages.installed_packages").into()
        };
        let mut panel = div()
            .id("bulk-action-panel")
            .role(gpui::Role::Dialog)
            .aria_label(c.language.ui("packages.upgrade_options"))
            .w(px(234.))
            .p(px(6.))
            .bg(c.card)
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .shadow_lg()
            .occlude()
            .focus_scope(focus)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_package_actions(cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_package_actions(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c.dim)
                    .font_weight(FontWeight::BOLD)
                    .px(px(10.))
                    .py(px(6.))
                    .child(title),
            );
        if !summary.upgrades
            && !summary.installs
            && m.load
                .data()
                .is_some_and(|data| Plans::new(scope, data).has_beta())
        {
            panel = panel.child(
                c.button(
                    "review-beta",
                    c.language.ui("packages.review_beta_updates"),
                    Some(Icon::FlaskConical),
                    Tone::Bare,
                    34.,
                )
                .w_full()
                .justify_start()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_package_actions(cx);
                    if let Some(m) = this.manage.as_mut() {
                        m.review_scope(true, cx);
                    }
                })),
            );
        }
        let reinstall = scope.installed_ids(true);
        panel = panel.child(
            c.button(
                "reinstall-packages",
                c.language.ui(if scope.selected {
                    "packages.reinstall_selected"
                } else if scope.searched {
                    "packages.reinstall_matches"
                } else {
                    "packages.reinstall_all"
                }),
                Some(Icon::RefreshCw),
                Tone::Bare,
                34.,
            )
            .justify_start()
            .text_color(c.text)
            .w_full()
            .when(reinstall.is_empty(), |d| {
                d.opacity(0.5).unavailable(c.language)
            })
            .when(!reinstall.is_empty(), |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.close_package_actions(cx);
                    if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                        m.workspace.review.selected = selected;
                        m.request_operation(
                            RequestedOperation::BulkReinstalled {
                                package_ids: reinstall.clone(),
                            },
                            cx,
                        );
                    }
                }))
            }),
        );
        if scope.selected {
            let remove = scope.installed_ids(false);
            panel = panel.child(
                c.button(
                    "remove-packages",
                    c.language.ui("packages.remove_selected"),
                    Some(Icon::Trash2),
                    Tone::BareDanger,
                    34.,
                )
                .justify_start()
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_package_actions(cx);
                    if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                        m.workspace.review.selected = selected;
                        m.request_operation(
                            RequestedOperation::BulkRemoved {
                                package_ids: remove.clone(),
                            },
                            cx,
                        );
                    }
                })),
            );
        }
        trigger.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(
                    px(if only_actions { 101. } else { s.control }),
                    px(s.control + 5.),
                ))
                .anchor(Anchor::TopRight)
                .child(panel),
        ))
    }

    fn close_package_actions(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.manage.as_mut() {
            m.workspace.bulk_menu = None;
            cx.notify();
        }
    }

    fn close_package_filters(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.manage.as_mut() {
            m.workspace.filters = None;
            cx.notify();
        }
    }

    fn package_filters(&self, c: Palette, s: Size, window: &Window, cx: &mut Context<Self>) -> Div {
        let m = self.manage.as_ref().unwrap();
        let repos = &m.load.data().unwrap().repositories;
        let hidden = &repos.hidden_user_repositories;
        let count = hidden.len()
            + usize::from(repos.hide_local_user_packages)
            + usize::from(repos.show_prerelease_packages);
        let label = if s.inner < 445. {
            String::new()
        } else if count == 0 {
            c.language.ui("common.filters").into()
        } else {
            c.language.message(
                "packages.filter_count",
                Values::new().var("count", count.to_string()),
            )
        };
        let button = c
            .button(
                "package-filters",
                label,
                Some(Icon::ListFilter),
                Tone::Solid,
                s.control,
            )
            .bg(c.field)
            .text_color(if count > 0 { c.accent } else { c.sub })
            .when(s.inner <= 800., |d| d.px(px(8.)))
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(m) = this.manage.as_mut() {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    m.workspace.filters = Some(focus);
                    cx.notify();
                }
            }));
        let trigger = div().flex().flex_col().flex_shrink_0().child(button);
        let Some(focus) = &m.workspace.filters else {
            return trigger;
        };
        let hint = |label: &'static str| {
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(c.sub)
                .child(label)
        };
        let divider = || {
            div()
                .my(px(7.))
                .w_full()
                .h_px()
                .bg(c.border)
                .flex_shrink_0()
        };
        let toggle = |id: String, label: String, on: bool, change: FilterChange| {
            line()
                .id(SharedString::from(id))
                .control(label.clone(), c)
                .role(gpui::Role::CheckBox)
                .aria_toggled(on.into())
                .h(px(35.))
                .w_full()
                .flex_shrink_0()
                .gap(px(11.))
                .text_size(px(13.))
                .cursor_pointer()
                .hover(move |d| d.bg(c.hover))
                .rounded(px(6.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(m) = this.manage.as_mut() {
                        if matches!(change, FilterChange::Prerelease(true)) {
                            // Only changing the saved preference requires confirmation.
                            m.workspace.filters = None;
                            m.prerelease_confirm = true;
                            cx.notify();
                        } else {
                            m.change_filters(change.clone(), cx)
                        }
                    }
                }))
                .child(check(c, on, false))
                .child(div().truncate().child(label))
        };
        let mut sources = Vec::new();
        if repos.use_official_repository {
            sources.push((
                "com.vrchat.repos.official",
                c.language.ui("packages.vrchat_official"),
            ));
        }
        if repos.use_curated_repository {
            sources.push((
                "com.vrchat.repos.curated",
                c.language.ui("packages.vrchat_curated"),
            ));
        }
        sources.extend(
            repos
                .user_repositories
                .iter()
                .map(|r| (r.id.as_str(), r.display_name.as_str())),
        );
        let mut panel = div()
            .id("package-filter-panel")
            .role(gpui::Role::Dialog)
            .aria_label(c.language.ui("packages.package_filters"))
            .flex()
            .flex_col()
            .w(px(246.))
            .bg(c.card)
            .border_1()
            .border_color(c.border)
            .rounded(px(13.))
            .p(px(15.))
            .shadow_lg()
            .text_color(c.text)
            .child(
                line()
                    .justify_between()
                    .mb(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(c.language.ui("common.filters"))
                    .child(
                        c.button("close-package-filters", "", Some(Icon::X), Tone::Bare, 24.)
                            .aria_label(c.language.ui("packages.close_filters"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_package_filters(cx))),
                    ),
            )
            .child(
                hint(c.language.ui("packages.package_sources"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(5.)),
            );
        for (id, name) in sources {
            let off = hidden.iter().any(|s| s == id);
            panel = panel.child(toggle(
                format!("source-{id}"),
                name.to_owned(),
                !off,
                FilterChange::Repository(id.to_owned(), off),
            ));
        }
        let panel = panel
            .child(toggle(
                "source-local".into(),
                c.language.ui("common.user_packages").into(),
                !repos.hide_local_user_packages,
                FilterChange::Local(repos.hide_local_user_packages),
            ))
            .child(hint(c.language.ui("packages.installed_visible")).my(px(5.)))
            .child(divider())
            .child(toggle(
                "package-prereleases".into(),
                c.language.ui("common.show_prereleases").into(),
                repos.show_prerelease_packages,
                FilterChange::Prerelease(!repos.show_prerelease_packages),
            ))
            .child(hint(c.language.ui("packages.include_betas_hint")).my(px(5.)))
            .child(divider())
            .child(
                c.button(
                    "reset-package-filters",
                    c.language.ui("logs.reset_filters"),
                    Some(Icon::RefreshCw),
                    Tone::Bare,
                    30.,
                )
                .justify_start()
                .px(px(3.))
                .text_color(c.text)
                .text_size(px(12.))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(m) = this.manage.as_mut() {
                        m.change_filters(FilterChange::Reset, cx)
                    }
                })),
            )
            .focus_scope(focus)
            .occlude()
            .max_h(window.viewport_size().height - px(28.))
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.dialog_scroll)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_package_filters(cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_package_filters(cx);
                    cx.stop_propagation();
                }
            }));
        trigger.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(
                    px(if s.inner < 445. {
                        s.control
                    } else if s.inner <= 800. {
                        82.
                    } else {
                        94.
                    }),
                    px(s.control + 5.),
                ))
                .anchor(Anchor::TopRight)
                .child(panel),
        ))
    }
}
