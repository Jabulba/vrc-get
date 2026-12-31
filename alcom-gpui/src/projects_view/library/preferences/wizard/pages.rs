// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::settings_surface::{backup_path_warning_keys, project_path_warning_keys};
use vrc_get_vpm::{
    VRCHAT_RECOMMENDED_6000_0_UNITY as EDITOR, VRCHAT_RECOMMENDED_6000_0_UNITY_HUB_LINK as INSTALL,
};

impl Page {
    pub(super) fn step_content(
        self,
        v: &ProjectsView,
        data: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let wizard = v.setup.as_ref().unwrap();
        match wizard.page() {
            Some(SetupPage::Appearance) => self.panel(self.interface(v, data, cx)),
            Some(SetupPage::UnityHub) => self.connect_hub(v, data, cx),
            Some(SetupPage::Unity) => self.check_editor(v, data, cx),
            Some(SetupPage::ProjectPath) => self.locations(v, data, false, cx),
            Some(SetupPage::Backups) => self.locations(v, data, true, cx),
            Some(SetupPage::SystemSetting) => self.links(wizard, data, cx),
            None => self.review(v, data, cx),
        }
    }

    fn status(self, found: bool, title: impl Into<SharedString>, description: &'static str) -> Row {
        let c = self.c;
        let (icon, color) = if found {
            (Icon::CircleCheck, c.accent)
        } else {
            (Icon::Info, c.warning)
        };
        Row::new(
            "",
            "",
            line()
                .w_full()
                .items_start()
                .gap(px(12.))
                .py(px(3.))
                .child(mark(icon, 21., color))
                .child(
                    column()
                        .flex_1()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_color(color)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title.into()),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c.sub)
                                .child(description),
                        ),
                ),
        )
    }

    fn notice(self, text: impl Into<SharedString>) -> Div {
        let c = self.c;
        line()
            .items_start()
            .gap(px(12.))
            .bg(c.warning.opacity(0.08))
            .rounded(px(9.))
            .text_size(px(13.))
            .text_color(c.warning)
            .mt(px(14.))
            .p(px(13.))
            .child(mark(Icon::TriangleAlert, 17., c.warning))
            .child(div().min_w_0().flex_1().child(text.into()))
    }

    fn connect_hub(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let missing = d.unity_hub.is_empty();
        let checking = v.setup.as_ref().unwrap().settings.refreshing();
        let (status, location) = if missing {
            let locate = self
                .button(
                    "locate-hub",
                    self.c.language.ui("setup.locate_unity_hub"),
                    Some(Icon::FolderOpen),
                )
                .on_click(cx.listener(|v, _, _, cx| v.pick_path(PickKind::UnityHub, cx)));
            (
                self.status(
                    false,
                    self.c.language.ui("editors.unity_hub_not_found"),
                    self.c
                        .language
                        .ui("setup.download_unity_hub_select_existing_installation"),
                ),
                Row::new(
                    self.c.language.ui("editors.already_installed"),
                    self.c.language.ui("setup.select_the_unity_hub_executable"),
                    locate,
                )
                .stack(420.),
            )
        } else {
            (
                self.status(
                    true,
                    self.c.language.ui("settings.unity_hub_detected"),
                    self.c
                        .language
                        .ui("setup.alcom_will_use_installation_look_editors"),
                ),
                self.path("Unity Hub", &d.unity_hub, Some(PickKind::UnityHub), cx),
            )
        };
        let mut rows = vec![status];
        rows.extend(self.hub_options(v, d, location, cx));
        let actions = line()
            .flex_wrap()
            .gap(px(9.))
            .justify_end()
            .mt(px(16.))
            .when(missing, |d| {
                d.child(
                    self.button(
                        "download-hub",
                        self.c.language.ui("common.download_unity_hub"),
                        Some(Icon::ExternalLink),
                    )
                    .when(self.s.inner < 360., |b| b.w_full())
                    .when((360. ..=410.).contains(&self.s.inner), |b| b.flex_grow(1.))
                    .on_click(cx.listener(|v, _, _, cx| {
                        let url = v.tr("setup:unity-hub:unity hub link").to_string();
                        if let Err(e) = v.setup.as_mut().unwrap().open_url(url, true) {
                            v.push_thrown_error(e, cx);
                        }
                    })),
                )
            })
            .child(
                self.button(
                    "recheck-hub",
                    if checking {
                        self.c.language.ui("common.checking")
                    } else {
                        self.c.language.ui("common.recheck")
                    },
                    Some(Icon::RefreshCw),
                )
                .when(self.s.inner < 360., |b| b.w_full())
                .when((360. ..=410.).contains(&self.s.inner), |b| b.flex_grow(1.))
                .when(!checking, |b| {
                    b.on_click(cx.listener(|v, _, _, cx| {
                        v.library.preferences.rechecking_hub = true;
                        v.setup.as_mut().unwrap().recheck_hub();
                        cx.notify();
                    }))
                }),
            );
        column().child(self.panel(rows)).child(actions)
    }

    fn check_editor(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let Self { c, s } = self;
        let wizard = v.setup.as_ref().unwrap();
        let installed = wizard.recommended_installed();
        let missing_hub = d.unity_hub.is_empty();
        let busy = wizard.settings.updating_unity_paths() || wizard.settings.refreshing();
        let detail = if installed {
            self.c
                .language
                .ui("setup.the_recommended_version_is_installed")
        } else if missing_hub {
            self.c.language.ui("setup.set_up_unity_hub_first_add")
        } else {
            self.c
                .language
                .ui("setup.can_install_now_choose_another_version")
        };
        let mut rows = vec![self.status(installed, format!("Unity {EDITOR}"), detail)];
        if !installed {
            let install = if missing_hub {
                self.button(
                    "setup-hub",
                    self.c.language.ui("setup.set_up_unity_hub"),
                    Some(Icon::ArrowLeft),
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.setup.as_mut().unwrap().goto(SetupPage::UnityHub);
                    cx.notify();
                }))
            } else {
                self.button(
                    "open-hub",
                    self.c.language.ui("common.open_unity_hub"),
                    Some(Icon::ExternalLink),
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Err(e) = v
                        .setup
                        .as_mut()
                        .unwrap()
                        .open_url(INSTALL.to_owned(), false)
                    {
                        v.push_thrown_error(e, cx);
                    }
                }))
            };
            let check = self
                .button(
                    "check-editor",
                    if busy {
                        self.c.language.ui("common.checking")
                    } else {
                        self.c.language.ui("common.check_installation")
                    },
                    Some(Icon::RefreshCw),
                )
                .when(!busy, |b| {
                    b.on_click(cx.listener(|v, _, _, cx| {
                        v.setup.as_mut().unwrap().recheck_unity();
                        cx.notify();
                    }))
                });
            rows.push(Row::new(
                "",
                "",
                line()
                    .w_full()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(9.))
                    .child(
                        install
                            .when(s.inner <= 410., |b| b.flex_grow(1.))
                            .when(s.inner < 360., |b| b.w_full()),
                    )
                    .child(
                        check
                            .when(s.inner <= 410., |b| b.flex_grow(1.))
                            .when(s.inner < 360., |b| b.w_full()),
                    ),
            ));
        }
        let (actions, editors) = self.editors(v, d, cx);
        let title = line()
            .flex_wrap()
            .justify_between()
            .gap(px(9.))
            .mt(px(21.))
            .mb(px(12.))
            .child(
                line()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(if s.inner <= 530. { 15. } else { 17. }))
                            .font_weight(FontWeight::BOLD)
                            .child(self.c.language.ui("setup.installed_editors")),
                    )
                    .child(
                        div()
                            .rounded_full()
                            .bg(c.soft)
                            .text_color(c.sub)
                            .text_size(px(12.))
                            .px(px(8.))
                            .child(d.unity_paths.len().to_string()),
                    ),
            )
            .child(actions.when(s.inner <= 440., |d| d.w_full().justify_between()));
        column()
            .child(self.panel(rows))
            .when(!installed && wizard.not_found_unity && !busy, |d| {
                d.child(self.notice(self.c.language.message(
                    "setup.editor_missing",
                    crate::i18n::Values::new().var("version", (EDITOR).to_string()),
                )))
            })
            .child(title)
            .child(self.panel(editors))
    }

    fn locations(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        backup: bool,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let c = self.c;
        let global = v.setup.as_ref().unwrap().settings.global();
        let windows = global.os_type == "WindowsNT";
        let (path, label, kind, icon, sample, warnings) = if backup {
            (
                &d.project_backup_path,
                self.c.language.ui("settings.backup_location"),
                PickKind::ProjectBackupPath,
                Icon::Archive,
                "MyWorld.zip",
                backup_path_warning_keys(&d.project_backup_path, windows, &global.app_data),
            )
        } else {
            (
                &d.default_project_path,
                self.c.language.ui("common.project_folder"),
                PickKind::ProjectDefaultPath,
                Icon::Folder,
                "MyWorld",
                project_path_warning_keys(&d.default_project_path, windows, &global.app_data),
            )
        };
        let mut rows = vec![self.path(label, path, Some(kind), cx)];
        if backup {
            rows.extend(self.backup_options(d, cx));
        }
        let separator = if windows { '\\' } else { '/' };
        let example = format!("{}{separator}{sample}", path.trim_end_matches(['/', '\\']));
        column()
            .child(self.panel(rows))
            .children(
                warnings
                    .into_iter()
                    .map(|key| self.notice(v.path_warning(key))),
            )
            .child(
                line()
                    .py(px(20.))
                    .px(px(4.))
                    .gap(px(12.))
                    .child(mark(icon, 20., c.accent))
                    .child(
                        column()
                            .flex_1()
                            .gap(px(3.))
                            .text_size(px(13.))
                            .child(div().text_color(c.sub).child(if backup {
                                self.c.language.ui("setup.example_backup")
                            } else {
                                self.c.language.ui("setup.example_project")
                            }))
                            .child(div().font_family("monospace").child(example)),
                    ),
            )
    }

    fn links(self, wizard: &SetupScreen, d: &SettingsData, cx: &mut Context<ProjectsView>) -> Div {
        let c = self.c;
        let enabled = d.use_alcom_for_vcc_protocol;
        let toggle =
            self.repository_links(wizard.settings.global().registers_alcom_scheme, enabled, cx);
        let small = self.s.inner <= 410.;
        let badge = |icon, name: &'static str| {
            line()
                .flex_shrink_0()
                .bg(c.field)
                .rounded(px(8.))
                .gap(px(if small { 5. } else { 9. }))
                .text_size(px(if small { 12. } else { 13. }))
                .px(px(if small { 6. } else { 13. }))
                .py(px(9.))
                .child(mark(icon, 20., c.accent))
                .child(name)
        };
        let route = line()
            .gap(px(if small { 6. } else { 12. }))
            .flex_wrap()
            .child(badge(Icon::Globe, self.c.language.ui("setup.browser")))
            .child(mark(Icon::ArrowRight, 16., c.sub))
            .child(if enabled {
                badge(Icon::Boxes, "ALCOM")
            } else {
                badge(
                    Icon::ExternalLink,
                    self.c.language.ui("common.system_default"),
                )
            });
        let warning = self
            .c
            .language
            .ui("setup.computer_name_contains_non_ascii_characters");
        column()
            .child(self.panel(vec![toggle, Row::new("", "", route)]))
            .when(wizard.bad_hostname, |d| d.child(self.notice(warning)))
    }

    fn review(self, v: &ProjectsView, d: &SettingsData, cx: &mut Context<ProjectsView>) -> Div {
        let wizard = v.setup.as_ref().unwrap();
        let c = self.c;
        let rows = wizard
            .nav()
            .pages
            .iter()
            .copied()
            .enumerate()
            .map(|(index, page)| {
                let (icon, detail) = match page {
                    SetupPage::Appearance => (
                        Icon::Palette,
                        format!(
                            "{} · {} · {}",
                            match v.theme_mode() {
                                ThemeMode::Dark => c.language.ui("common.dark"),
                                ThemeMode::Light => c.language.ui("common.light"),
                                ThemeMode::System => c.language.ui("common.system"),
                            },
                            v.library.prefs.accent.label(c.language),
                            if self.s.compact {
                                self.c.language.ui("common.compact")
                            } else {
                                self.c.language.ui("common.comfortable")
                            }
                        ),
                    ),
                    SetupPage::UnityHub => (
                        Icon::Box,
                        if d.unity_hub.is_empty() {
                            self.c.language.ui("setup.set_up_later").into()
                        } else {
                            d.unity_hub.clone()
                        },
                    ),
                    SetupPage::Unity => (
                        Icon::Layers,
                        if wizard.recommended_installed() {
                            EDITOR.to_string()
                        } else {
                            self.c.language.message(
                                "setup.editor_count",
                                crate::i18n::Values::new()
                                    .var("installed", (d.unity_paths.len()).to_string()),
                            )
                        },
                    ),
                    SetupPage::ProjectPath => (Icon::Folder, d.default_project_path.clone()),
                    SetupPage::Backups => (
                        Icon::Archive,
                        format!(
                            "{} · {}{}",
                            d.project_backup_path,
                            Choice::backup(d).label(c.language),
                            if d.exclude_vpm_packages_from_backup {
                                self.c.language.ui("setup.vpm_packages_excluded")
                            } else {
                                ""
                            }
                        ),
                    ),
                    SetupPage::SystemSetting => (
                        Icon::Link,
                        if d.use_alcom_for_vcc_protocol {
                            self.c.language.ui("setup.open_with_alcom")
                        } else {
                            self.c.language.ui("setup.use_system_default")
                        }
                        .into(),
                    ),
                };
                line()
                    .id(page.id())
                    .control(label(Some(page), self.c.language), c)
                    .flex_shrink_0()
                    .py(px(if self.s.compact { 9. } else { 14. }))
                    .when(index > 0, |d| d.border_t_1().border_color(c.border))
                    .debug_selector(move || format!("review-{}", page.id()))
                    .cursor_pointer()
                    .w_full()
                    .gap(px(if self.s.inner <= 410. { 9. } else { 14. }))
                    .text_color(c.text)
                    .hover(move |d| d.text_color(c.accent))
                    .when(self.s.inner > 340., |d| d.child(mark(icon, 18., c.accent)))
                    .child(
                        column()
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label(Some(page), self.c.language)),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(c.sub)
                                    .child(detail),
                            ),
                    )
                    .child(mark(Icon::ChevronRight, 16., c.sub))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.setup.as_mut().unwrap().goto(page);
                        cx.notify();
                    }))
            });
        self.panel_frame().children(rows)
    }
}
