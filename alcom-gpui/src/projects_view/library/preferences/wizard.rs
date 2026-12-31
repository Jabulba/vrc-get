// SPDX-License-Identifier: MPL-2.0

//! The full-window first-run walkthrough. Pages reuse the Settings form
//! and its overlays. Only the center pane scrolls.

mod pages;
mod progress;

use super::*;
use crate::setup::SetupNav;

fn label(page: Option<SetupPage>, lang: crate::i18n::Language) -> &'static str {
    match page {
        Some(SetupPage::Appearance) => lang.ui("common.appearance"),
        Some(SetupPage::UnityHub) => "Unity Hub",
        Some(SetupPage::Unity) => lang.ui("common.unity_editor"),
        Some(SetupPage::ProjectPath) => lang.ui("common.project_folder"),
        Some(SetupPage::Backups) => lang.ui("common.backups"),
        Some(SetupPage::SystemSetting) => lang.ui("settings.repository_links"),
        None => lang.ui("common.review"),
    }
}

fn heading(page: Option<SetupPage>, lang: crate::i18n::Language) -> (&'static str, String) {
    match page {
        Some(SetupPage::Appearance) => (
            lang.ui("setup.welcome_to_alcom"),
            lang.ui("setup.welcome_hint").into(),
        ),
        Some(SetupPage::UnityHub) => (
            lang.ui("setup.connect_unity_hub"),
            lang.ui("setup.hub_hint").into(),
        ),
        Some(SetupPage::Unity) => (
            lang.ui("setup.check_your_unity_editor"),
            lang.message(
                "setup.editor_recommendation",
                crate::i18n::Values::new().var(
                    "version",
                    (vrc_get_vpm::VRCHAT_RECOMMENDED_6000_0_UNITY).to_string(),
                ),
            ),
        ),
        Some(SetupPage::ProjectPath) => (
            lang.ui("setup.choose_a_project_folder"),
            lang.ui("setup.path_hint").into(),
        ),
        Some(SetupPage::Backups) => (
            lang.ui("setup.project_backups"),
            lang.ui("setup.backup_hint").into(),
        ),
        Some(SetupPage::SystemSetting) => (
            lang.ui("setup.open_repository_links"),
            lang.ui("setup.links_hint").into(),
        ),
        None => (
            lang.ui("setup.your_workspace_is_ready"),
            lang.ui("setup.ready_hint").into(),
        ),
    }
}

impl ProjectsView {
    fn leave_setup(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = self.setup.take() else {
            return;
        };
        if screen.from_settings {
            self.settings = Some(screen.settings);
        } else {
            self.close_transients();
        }
        cx.notify();
    }

    pub(in crate::projects_view) fn setup_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.watch_settings(cx);
        let (c, mut s) = self.library_metrics(window);
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let small = width <= 930.;
        let side = if s.mobile {
            0.
        } else if small {
            265.
        } else {
            (width * 0.35).clamp(295., 630.)
        };
        let pane = width - side;
        let short = !s.mobile && height <= 680.;
        let inset = if s.mobile {
            (width * 0.04).clamp(14., 28.)
        } else if small {
            26.
        } else {
            (pane * 0.05).clamp(26., 84.)
        };
        s.inner = (pane - inset * 2.).clamp(1., 660.);
        let page = Page { c, s };
        let wizard = self.setup.as_ref().unwrap();
        let nav = wizard.nav();
        let index = usize::try_from(nav.current_index()).unwrap_or(nav.pages.len());
        let progress = page.progress(nav, self.library.prefs.accent, width, height, side, cx);
        let busy = wizard.saving() || self.library.preferences.busy;
        let exit_palette = if s.mobile {
            Palette {
                sub: gpui::rgb(0xffffff),
                hover: gpui::rgb(0x272b3b),
                ..c
            }
        } else {
            c
        };
        let exit = exit_palette
            .button(
                "exit-setup",
                self.language.ui("setup.exit_setup"),
                Some(Icon::X),
                Tone::Bare,
                33.,
            )
            .debug_selector(|| "exit-setup".into())
            .text_size(px(if s.mobile { 12. } else { 13. }))
            .px(px(10.))
            .when(s.mobile, |b| b.bg(gpui::rgba(0x10111acc)))
            .when(!busy, |b| {
                b.on_click(cx.listener(|v, _, _, cx| v.leave_setup(cx)))
            })
            .when(busy, |b| b.unavailable(self.language).opacity(0.55));
        let header = line()
            .justify_end()
            .flex_shrink_0()
            .when(!s.mobile, |d| {
                d.px(px(if small { 15. } else { 24. })).py(px(if short {
                    10.
                } else if small {
                    13.
                } else {
                    20.
                }))
            })
            .when(s.mobile, |d| d.absolute().top(px(15.)).right(px(s.pad)))
            .child(exit);
        let (title, detail) = heading(nav.page, c.language);
        let font = if width <= 370. {
            24.
        } else if s.mobile || short {
            27.
        } else {
            (pane * 0.046).clamp(28., 39.)
        };
        let content = column()
            .w_full()
            .max_w(px(s.inner))
            .mx_auto()
            .my_auto()
            .flex_shrink_0()
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c.accent)
                    .line_height(px(16.))
                    .child(
                        c.language.message(
                            "setup.step",
                            Values::new()
                                .var("step", (index + 1).to_string())
                                .var("total", nav.pages.len().saturating_add(1).to_string()),
                        ),
                    ),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(font))
                    .line_height(px(font * 1.18))
                    .my(px(if s.mobile || short { 6. } else { 9. }))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(if s.mobile || short { 14. } else { 15. }))
                    .line_height(px(if s.mobile { 22. } else { 23. }))
                    .max_w(px(555.))
                    .text_color(c.sub)
                    .mb(px(if small || short || s.compact {
                        18.
                    } else {
                        26.
                    }))
                    .child(detail),
            )
            .child(match &wizard.settings.load {
                SettingsLoad::Loaded(data) => page.step_content(self, data, cx),
                SettingsLoad::Failed(error) => column()
                    .gap(px(14.))
                    .items_start()
                    .child(error.clone())
                    .child(
                        page.button(
                            "retry-setup",
                            self.language.ui("common.retry"),
                            Some(Icon::RefreshCw),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.setup.as_mut().unwrap().settings.load();
                            cx.notify();
                        })),
                    ),
                _ => div()
                    .text_color(c.sub)
                    .child(self.language.ui("setup.loading_settings")),
            });
        let body = column()
            .id(("setup-body", index))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.setup_scroll)
            .px(px(inset))
            .pt(px(if short { 10. } else { 18. }))
            .pb(px(if s.mobile || short { 15. } else { 22. }))
            .child(content);
        let footer = page.footer(
            nav,
            busy || wizard.settings.load.data().is_none(),
            if s.mobile || short {
                (12., 12.)
            } else if small {
                (17., 17.)
            } else {
                (22., 30.)
            },
            cx,
        );
        let mut main = column().flex_1().min_h_0();
        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .overflow_hidden()
            .bg(c.base)
            .text_color(c.text)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(progress);
        if s.mobile {
            root = root.flex_col().child(header);
        } else {
            main = main.child(header);
        }
        let overlay = self.settings_overlay(c, s, window, cx);
        self.library.navigation.overlay(
            overlay.is_some() || self.update_dialog.is_some(),
            window,
            cx,
        );
        root.child(main.child(body).child(footer)).children(overlay)
    }
}

impl Page {
    fn footer(
        self,
        nav: &SetupNav,
        disabled: bool,
        padding: (f32, f32),
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let Self { c, s } = self;
        let height = if s.mobile { 38. } else { 42. };
        let label = match nav.page {
            None => self.c.language.ui("setup.open_projects"),
            Some(page) if page.is_finished(nav.flags) && nav.next_page().is_none() => {
                self.c.language.ui("setup.return_to_review")
            }
            Some(_) => self.c.language.ui("common.continue"),
        };
        let next = c
            .button("setup-next", label, None, Tone::Primary, height)
            .debug_selector(|| "setup-next".into())
            .px(px(if s.inner <= 370. { 11. } else { 20. }))
            .gap(px(10.))
            .child(mark(Icon::ArrowRight, 16., c.on_accent))
            .when(disabled, |b| b.opacity(0.55).unavailable(self.c.language))
            .when(!disabled, |b| {
                b.on_click(cx.listener(|v, _, _, cx| {
                    v.setup.as_mut().unwrap().next();
                    cx.notify();
                }))
            });
        line()
            .w_full()
            .max_w(px(s.inner))
            .flex_shrink_0()
            .mx_auto()
            .pt(px(padding.0))
            .pb(px(padding.1))
            .border_t_1()
            .border_color(c.border)
            .when(nav.prev_page().is_some(), |d| {
                d.child(
                    c.button(
                        "setup-back",
                        self.c.language.ui("common.back"),
                        Some(Icon::ArrowLeft),
                        Tone::Bare,
                        height,
                    )
                    .debug_selector(|| "setup-back".into())
                    .px(px(7.))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.setup.as_mut().unwrap().back();
                        cx.notify();
                    })),
                )
            })
            .child(div().flex_1())
            .child(next)
    }
}
