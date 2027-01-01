// SPDX-License-Identifier: MPL-2.0

use super::*;
use style::{Tone, logo, mark};

fn reminder_dot(ink: gpui::Rgba, right: f32) -> Div {
    div()
        .absolute()
        .top(px(6.))
        .right(px(right))
        .size(px(6.))
        .rounded_full()
        .bg(ink)
}

impl ProjectsView {
    pub(in crate::projects_view) fn profile_busy_notice(&self, window: &Window) -> Div {
        let (c, _) = self.library_metrics(window);
        let title = self.language.ui("library.close_alcom");
        let detail = self.language.ui("library.close_alcom_detail");
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .bg(c.base)
            .child(
                div()
                    .id("profile-busy")
                    .debug_selector(|| "profile-busy".into())
                    .role(gpui::Role::Status)
                    .aria_label(format!("{title}. {detail}"))
                    .w_full()
                    .max_w(px(440.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .bg(c.card)
                    .border_1()
                    .border_color(c.border)
                    .rounded(px(16.))
                    .p(px(28.))
                    .child(mark(Icon::LockKeyhole, 26., c.accent))
                    .child(
                        div()
                            .text_color(c.text)
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_color(c.sub)
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .child(detail),
                    ),
            )
    }

    pub(in crate::projects_view) fn library_metrics(&self, window: &Window) -> (Palette, Size) {
        let theme = self.theme_state.theme();
        (
            Palette {
                language: self.language,
                motion: self
                    .settings_form()
                    .and_then(|s| s.load.data())
                    .map(|d| d.gui_animation)
                    .unwrap_or_else(|| self.env.config.get().gui_animation),
                ..Palette::new(theme.is_dark, self.library.prefs.accent)
            },
            Size::new(
                window.viewport_size().width.into(),
                theme.compact,
                self.library.prefs.collapsed,
            ),
        )
    }

    pub(in crate::projects_view) fn library_sidebar(
        &self,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let slim = s.sidebar <= 183.;
        let projects = self.library_open() || self.manage.is_some();
        let selected_tab = self.packages.as_ref().map(PackagesScreen::tab);
        let stars = match &self.state {
            ProjectListState::Loaded(data) => {
                data.projects().iter().filter(|p| p.favorite()).count()
            }
            _ => 0,
        };
        let nav_item = |key: &'static str, glyph: Icon, active: bool, ink: gpui::Rgba| {
            let height = if s.compact { 35. } else { 42. };
            let label: SharedString = match key {
                "logs" => c.language.ui("common.logs").into(),
                "settings" => c.language.ui("common.settings").into(),
                "projects" => c.language.ui("common.projects").into(),
                "projects:template-category:favorites" => {
                    c.language.ui("packages.favorites").into()
                }
                "packages:repositories" => c.language.ui("common.repositories").into(),
                "packages:user packages" => c.language.ui("common.user_packages").into(),
                "packages:templates" => c.language.ui("common.templates").into(),
                _ => self.tr(key),
            };
            div()
                .id(key)
                .control(label.clone(), c)
                .aria_selected(active)
                .h(px(height))
                .w_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(if slim { 9. } else { 12. }))
                .text_size(px(if s.compact || slim { 13. } else { 14. }))
                .text_color(ink)
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .rounded(px(9.))
                .cursor_pointer()
                .when(s.rail, |e| e.justify_center())
                .child(mark(glyph, 18., ink))
                .when(!s.rail, |e| {
                    e.px(px(if slim { 9. } else { 13. })).child(
                        div()
                            .min_w_0()
                            .line_clamp(2)
                            .line_height(px(16.))
                            .child(label),
                    )
                })
        };
        let link = |key, glyph, active| {
            nav_item(key, glyph, active, if active { c.accent } else { c.sub })
                .when(active, |e| e.bg(c.wash))
                .hover(move |e| e.bg(c.hover).text_color(c.text))
        };
        let toggle = c
            .button(
                "collapse-sidebar",
                "",
                Some(if s.mobile {
                    Icon::X
                } else if s.rail {
                    Icon::PanelLeftOpen
                } else {
                    Icon::PanelLeftClose
                }),
                Tone::Bare,
                30.,
            )
            .aria_label(if s.mobile {
                c.language.ui("library.close_sidebar")
            } else if s.rail {
                c.language.ui("library.expand_sidebar")
            } else {
                c.language.ui("library.collapse_sidebar")
            })
            .aria_expanded(!s.rail)
            .on_click(cx.listener(move |this, _, _, cx| {
                if s.mobile {
                    this.library.menu = None;
                } else {
                    let collapsed = !this.library.prefs.collapsed;
                    this.edit_library_preferences(cx, move |prefs| prefs.collapsed = collapsed);
                }
                cx.notify();
            }));
        let title = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .text_color(c.accent)
            .child(
                logo()
                    .text_color(c.accent)
                    .when(s.sidebar <= 168., |d| d.w(px(28.)).h(px(30.))),
            )
            .when(!s.rail, |e| {
                e.child(
                    div()
                        .text_color(c.text)
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_size(px(if slim { 17. } else { 21. }))
                        .child("ALCOM"),
                )
            });
        let mut sidebar = div()
            .id("library-sidebar")
            .role(gpui::Role::Navigation)
            .aria_label(c.language.ui("library.workspace"))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h_full()
            .w(px(s.sidebar))
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.sidebar_scroll)
            .px(px(if s.sidebar <= 62. {
                7.
            } else if s.rail {
                11.
            } else if slim {
                9.
            } else {
                14.
            }))
            .bg(c.nav)
            .border_r_1()
            .border_color(c.border)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(match (s.rail, s.compact) {
                        (true, false) => 110.,
                        (true, true) => 94.,
                        (false, true) => 74.,
                        _ if slim => 83.,
                        _ => 94.,
                    }))
                    .when(!s.rail, |e| {
                        e.pl(px(if slim { 3. } else { 9. })).justify_between()
                    })
                    .when(s.rail, |e| e.flex_col().justify_center().gap(px(8.)))
                    .child(title)
                    .child(toggle),
            )
            .child(
                link(
                    "projects",
                    Icon::PanelsTopLeft,
                    projects && !self.library.favorites,
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_collection(false, cx))),
            )
            .child(
                link(
                    "projects:template-category:favorites",
                    Icon::Star,
                    projects && self.library.favorites,
                )
                .mt(px(4.))
                .when(!s.rail, |e| {
                    e.child(div().flex_1())
                        .child(div().text_size(px(12.)).child(stars.to_string()))
                })
                .on_click(cx.listener(|this, _, _, cx| this.open_collection(true, cx))),
            )
            .child(if s.rail {
                div().mx(px(8.)).my(px(15.)).h_px().bg(c.border)
            } else {
                div()
                    .ml(px(13.))
                    .mt(px(28.))
                    .mb(px(6.))
                    .text_size(px(11.))
                    .text_color(c.dim)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr("resources").to_uppercase())
            });
        for (tab, icon) in [
            (PackagesTab::Repositories, Icon::Boxes),
            (PackagesTab::UserPackages, Icon::Package),
            (PackagesTab::Templates, Icon::LayoutTemplate),
        ] {
            sidebar = sidebar.child(
                link(tab.label_key(), icon, Some(tab) == selected_tab)
                    .mt(px(4.))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_resource(tab, cx))),
            );
        }
        sidebar
            .child(div().flex_1().min_h(px(24.)))
            .when(self.library.editor_missing, |e| {
                let hint = self.tr("sidebar:unity not installed");
                e.child(
                    nav_item("setup:unity:heading", Icon::Box, true, c.warning)
                        .debug_selector(|| "editor-reminder".into())
                        .aria_label(self.tr("setup:unity:heading"))
                        .relative()
                        .mb(px(4.))
                        .bg(c.warning.opacity(0.1))
                        .hover(move |d| d.bg(c.warning.opacity(0.16)).text_color(c.warning))
                        .tooltip(move |_, cx| cx.new(|_| style::Hint(hint.to_string(), c)).into())
                        .when(s.rail, |d| d.child(reminder_dot(c.warning, 6.)))
                        .on_click(cx.listener(|v, _, w, cx| v.open_editor_dialog(w, cx))),
                )
            })
            .when(self.available_update.is_some(), |e| {
                e.child(
                    link("sidebar:update alcom", Icon::ArrowDownToLine, true)
                        .debug_selector(|| "update-reminder".into())
                        .relative()
                        .when(s.rail, |e| e.child(reminder_dot(c.accent, 6.)))
                        .mb(px(4.))
                        .on_click(cx.listener(|this, _, _, cx| this.check_for_update(cx))),
                )
            })
            .child(
                link("logs", Icon::SquareTerminal, self.logs.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.open_logs(cx))),
            )
            .child(
                link("settings", Icon::Settings, self.settings.is_some())
                    .mt(px(4.))
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
            .child(
                div()
                    .mt(px(14.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(c.border)
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .when(s.rail, |e| e.justify_center())
                    .when(!s.rail, |e| {
                        e.pl(px(12.)).child(
                            div()
                                .flex_1()
                                .text_color(c.dim)
                                .text_size(px(12.))
                                .child(format!("ALCOM {}", self.app_version)),
                        )
                    })
                    .child(self.scheme_button(c, s, cx)),
            )
    }

    fn scheme_button(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Stateful<Div> {
        let dark = self.theme_state.theme().is_dark;
        c.button(
            "toggle-color-scheme",
            "",
            Some(if dark { Icon::Sun } else { Icon::Moon }),
            Tone::Bare,
            s.control,
        )
        .aria_label(if dark {
            c.language.ui("library.switch_to_light_mode")
        } else {
            c.language.ui("library.switch_to_dark_mode")
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.apply_library_theme(
                if dark {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                },
                cx,
            )
        }))
    }

    pub(in crate::projects_view) fn mobile_header(
        &self,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .h(px(54.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .bg(c.nav)
            .border_b_1()
            .border_color(c.border)
            .child(
                c.button("open-sidebar", "", Some(Icon::Menu), Tone::Bare, 35.)
                    .aria_label(c.language.ui("library.open_sidebar"))
                    .debug_selector(|| "open-sidebar".into())
                    .relative()
                    .when(self.available_update.is_some(), |d| {
                        d.child(reminder_dot(c.accent, 4.).top(px(3.)))
                    })
                    .when(self.library.editor_missing, |d| {
                        let right = if self.available_update.is_some() {
                            12.
                        } else {
                            4.
                        };
                        d.child(reminder_dot(c.warning, right).top(px(3.)))
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        let focus = cx.focus_handle();
                        focus.focus(window, cx);
                        this.open_menu = None;
                        this.library.menu = Some(Panel::Drawer(focus));
                        cx.notify();
                    })),
            )
            .child(logo().text_color(c.accent).w(px(24.)).h(px(26.)))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child("ALCOM"),
            )
            .child(div().flex_1())
            .child(self.scheme_button(c, s, cx))
    }

    pub(in crate::projects_view) fn library_drawer(
        &mut self,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let Some(Panel::Drawer(focus)) = &self.library.menu else {
            return None;
        };
        if !s.mobile {
            self.library.menu = None;
            return None;
        }
        let drawer = self
            .library_sidebar(c, Size { sidebar: 226., ..s }, cx)
            .focus_scope(focus)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.library.menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.library.menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        Some(
            div()
                .id("drawer-shade")
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x08091191))
                .occlude()
                .child(drawer),
        )
    }

    pub(in crate::projects_view) fn library_header(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let query = self.search_query.trim().to_lowercase();
        let count = {
            let accepts = self.library.matcher(&query, c.language);
            match &self.state {
                ProjectListState::Loaded(data) => {
                    data.projects().iter().filter(|p| accepts(p)).count()
                }
                _ => 0,
            }
        };
        let loading = self.loading();
        let search = self
            .search_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.library
            .list_focus
            .get_or_insert_with(|| cx.focus_handle());
        let narrow = s.inner < 575.;
        let slim = s.inner < 1061.;
        let title = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(s.control))
                    .text_size(px(if s.compact || narrow {
                        25.
                    } else if s.pad <= 19. {
                        27.
                    } else {
                        30.
                    }))
                    .child(c.language.ui(if self.library.favorites {
                        "packages.favorites"
                    } else {
                        "common.projects"
                    })),
            )
            .child(
                div()
                    .rounded(px(7.))
                    .px(px(8.))
                    .py(px(2.))
                    .bg(c.soft)
                    .text_color(c.sub)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count.to_string()),
            )
            .child(
                c.button(
                    "alcom-projects-refresh",
                    "",
                    Some(Icon::RefreshCw),
                    Tone::Bare,
                    31.,
                )
                .aria_label(c.language.ui("library.refresh_projects"))
                .when(loading, |e| e.opacity(0.5).unavailable(c.language))
                .when(!loading, |e| {
                    e.on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                }),
            );

        let actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .when(narrow, |d| d.w_full())
            .gap(px(if s.inner <= 395. { 7. } else { 10. }))
            .min_w_0()
            .child(
                c.button(
                    "alcom-add-existing",
                    c.language.ui("common.add_existing"),
                    Some(Icon::FolderPlus),
                    Tone::Solid,
                    s.control,
                )
                .when(narrow, |b| b.flex_grow(1.))
                .when(s.inner <= 395., |b| {
                    b.px(px(8.)).gap(px(5.)).text_size(px(13.))
                })
                .on_click(cx.listener(|this, _, _, cx| this.add_existing_project(cx))),
            )
            .child(
                c.button(
                    "alcom-create-project",
                    c.language.ui("common.new_project"),
                    Some(Icon::Plus),
                    Tone::Primary,
                    s.control,
                )
                .when(narrow, |b| b.flex_grow(1.))
                .when(s.inner <= 395., |b| {
                    b.px(px(8.)).gap(px(5.)).text_size(px(13.))
                })
                .on_click(cx.listener(|this, _, _, cx| this.start_create_project(cx))),
            );
        let field = self.workspace_search(search, c, s, window, cx);
        let tabs = || {
            div()
                .flex()
                .items_center()
                .h(px(s.control))
                .bg(c.field)
                .border_1()
                .border_color(c.border)
                .p(px(3.))
                .gap(px(2.))
                .rounded(px(9.))
                .flex_shrink_0()
        };
        let mut filters = tabs();
        for (filter, label) in [
            (Filter::All, SharedString::from(c.language.ui("common.all"))),
            (Filter::Worlds, self.tr("projects:type:worlds")),
            (Filter::Avatars, self.tr("projects:type:avatars")),
        ] {
            let active = self.library.filter == filter;
            filters = filters.child(
                c.button(
                    ("project-type", filter as usize),
                    label,
                    None,
                    Tone::Bare,
                    s.control - 8.,
                )
                .px(px(if narrow {
                    7.
                } else if slim {
                    8.
                } else {
                    11.
                }))
                .text_size(px(13.))
                .rounded(px(6.))
                .aria_toggled(active.into())
                .when(active, |e| e.bg(c.hover).text_color(c.text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.library.filter = filter;
                    this.library.reset_scroll();
                    cx.notify();
                })),
            );
        }
        let mut views = tabs();
        let icons_only = s.inner <= 795. && (s.inner > 696. || s.inner <= 540.);
        for (mode, icon, label) in [
            (
                LibraryView::Gallery,
                Icon::LayoutGrid,
                c.language.ui("common.gallery"),
            ),
            (
                LibraryView::List,
                Icon::LayoutList,
                c.language.ui("common.list"),
            ),
            (
                LibraryView::Split,
                Icon::Columns2,
                c.language.ui("common.split"),
            ),
        ] {
            let active = self.library.prefs.view == mode;
            views = views.child(
                c.button(
                    ("library-view", mode as usize),
                    if icons_only { "" } else { label },
                    Some(icon),
                    if active { Tone::Active } else { Tone::Bare },
                    s.control - 8.,
                )
                .px(px(if icons_only {
                    4.
                } else if slim {
                    7.
                } else {
                    10.
                }))
                .text_size(px(13.))
                .rounded(px(6.))
                .aria_label(label)
                .aria_toggled(active.into())
                .when(icons_only, |e| e.w(px(33.)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_layout(mode, cx))),
            );
        }
        let sort_key = listing::SORT_OPTIONS
            .iter()
            .find(|(key, _)| *key == self.sorting.key())
            .unwrap()
            .1;
        let sort_title = if s.inner < 405. {
            "".into()
        } else if self.sorting.key() == SortingKey::LastModified {
            c.language.ui("common.last_modified").into()
        } else {
            self.tr(sort_key)
        };
        let sort = c
            .button(
                "library-sort",
                sort_title,
                Some(if descending(self.sorting) {
                    Icon::ArrowDownWideNarrow
                } else {
                    Icon::ArrowUpNarrowWide
                }),
                Tone::Solid,
                s.control,
            )
            .aria_label(c.language.message(
                if descending(self.sorting) {
                    "library.sort_by_descending"
                } else {
                    "library.sort_by_ascending"
                },
                Values::new().var("label", self.tr(sort_key).to_string()),
            ))
            .bg(c.field)
            .text_color(c.sub)
            .on_click(cx.listener(|this, e, _, cx| {
                this.open_menu = None;
                this.library.menu = ContextMenu::position_from_event(e).map(Panel::Sort);
                cx.notify();
            }));
        let display = self.display_trigger(c, s, window, cx);
        let mut toolbar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(if slim { 9. } else { 12. }))
            .child(field);
        if s.inner <= 696. {
            toolbar = toolbar.child(views).child(display).child(
                div()
                    .flex()
                    .w_full()
                    .gap(px(10.))
                    .items_center()
                    .child(filters)
                    .child(div().flex_1())
                    .child(sort),
            );
        } else {
            toolbar = toolbar
                .child(filters)
                .when(s.inner > 930., |t| {
                    t.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(px(((s.inner - 850.) / 2.).max(s.inner - 1030.))),
                    )
                })
                .child(sort)
                .child(views)
                .child(display);
        }
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(if s.compact {
                15.
            } else if s.pad <= 15. {
                16.
            } else if s.pad <= 24. {
                19.
            } else {
                24.
            }))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(title)
                    .child(actions),
            )
            .child(toolbar)
    }
}
