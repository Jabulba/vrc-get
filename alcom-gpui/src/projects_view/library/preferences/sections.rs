// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::settings_surface::{backup_path_warning_keys, project_path_warning_keys};

enum Content {
    Previews,
    Panel(Vec<Row>),
}

struct Groups<'a> {
    view: &'a ProjectsView,
    page: Page,
    words: Vec<String>,
    sections: Vec<Div>,
}

impl Groups<'_> {
    fn visible(&self, tab: Tab) -> bool {
        !self.words.is_empty() || self.view.library.preferences.tab == tab
    }

    fn group(
        &mut self,
        tab: Tab,
        title: &'static str,
        keywords: &str,
        actions: Div,
        content: Content,
        cx: &mut Context<ProjectsView>,
    ) {
        let Page { c, s } = self.page;
        let small = s.inner <= 530.;
        let searching = !self.words.is_empty();
        if searching {
            // Keep options with their context, including conditional path
            // controls. The row hints never include environment values.
            let mut text = format!("{} {title} {keywords}", tab.label(c.language));
            if let Content::Panel(rows) = &content {
                for row in rows {
                    text.push(' ');
                    text.push_str(&row.label);
                    text.push(' ');
                    text.push_str(&row.hint);
                }
            }
            let text = text.to_lowercase();
            if !self.words.iter().all(|word| text.contains(word)) {
                return;
            }
        }
        let heading = line()
            .gap(px(8.))
            .flex_wrap()
            .when(searching, |d| {
                d.child(
                    line()
                        .id(title)
                        .control(format!("{} · {title}", tab.label(c.language)), c)
                        .text_size(px(15.))
                        .cursor_pointer()
                        .text_color(c.sub)
                        .gap(px(6.))
                        .child(tab.label(c.language))
                        .child(mark(Icon::ChevronRight, 14., c.sub))
                        .hover(move |d| d.text_color(c.accent))
                        .on_click(cx.listener(move |v, _, _, cx| v.settings_tab(tab, cx))),
                )
            })
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(22.))
                    .text_size(px(if small { 16. } else { 18. }))
                    .child(title),
            );
        let header = line()
            .flex_wrap()
            .gap(px(10.))
            .justify_between()
            .mb(px(if small {
                10.
            } else if s.compact {
                9.
            } else {
                12.
            }))
            .child(heading)
            .child(actions);
        let content = match content {
            Content::Previews => self.page.previews(self.view, cx),
            Content::Panel(rows) => self.page.panel(rows),
        };
        self.sections.push(
            column()
                .flex_shrink_0()
                .mt(px(if small {
                    18.
                } else if s.compact {
                    17.
                } else {
                    24.
                }))
                .child(header)
                .child(content),
        );
    }
}

impl Page {
    pub(super) fn button(
        self,
        id: &'static str,
        label: &'static str,
        icon: Option<Icon>,
    ) -> Stateful<Div> {
        self.c
            .button(id, label, icon, Tone::Solid, 34.)
            .flex_shrink_0()
            .debug_selector(move || id.into())
            .text_size(px(13.))
    }
    fn link(self, label: &'static str, icon: Icon) -> Stateful<Div> {
        self.c
            .button(label, label, Some(icon), Tone::Bare, 31.)
            .px(px(6.))
            .text_size(px(13.))
            .debug_selector(move || label.into())
    }

    pub(super) fn sections(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> Vec<Div> {
        let Self { c, s } = self;
        let ws = &v.library.preferences;
        let mut groups = Groups {
            page: self,
            view: v,
            words: ws.query.split_whitespace().map(str::to_lowercase).collect(),
            sections: vec![],
        };
        if groups.visible(Tab::Appearance) {
            let covers = line()
                .gap(px(9.))
                .text_size(px(if s.inner <= 380. { 12. } else { 13. }))
                .text_color(c.sub)
                .font_weight(FontWeight::MEDIUM)
                .child(self.c.language.ui("library.project_covers"))
                .child(self.covers_toggle(&v.library.prefs, cx));
            groups.group(
                Tab::Appearance,
                self.c.language.ui("settings.project_view"),
                self.c.language.ui("settings.project_view_keywords"),
                covers,
                Content::Previews,
                cx,
            );
            let reset = div().child(
                self.link(
                    self.c.language.ui("common.reset_appearance"),
                    Icon::RotateCcw,
                )
                .on_click(cx.listener(|v, _, w, cx| v.confirm_setting(Confirmation::Reset, w, cx))),
            );
            let rows = self.interface(v, d, cx);
            groups.group(
                Tab::Appearance,
                self.c.language.ui("settings.interface"),
                self.c.language.ui("settings.appearance_keywords"),
                reset,
                Content::Panel(rows),
                cx,
            );
        }
        if groups.visible(Tab::Unity) {
            self.unity(&mut groups, d, cx);
        }
        if groups.visible(Tab::Projects) {
            self.projects(&mut groups, d, cx);
        }
        if groups.visible(Tab::Packages) {
            self.packages(&mut groups, d, cx);
        }
        if groups.visible(Tab::System) {
            self.system(&mut groups, d, cx);
        }
        if groups.visible(Tab::About) {
            self.about(&mut groups, d, cx);
        }
        groups.sections
    }

    pub(super) fn path(
        self,
        title: &'static str,
        path: &str,
        kind: Option<PickKind>,
        cx: &mut Context<ProjectsView>,
    ) -> Row {
        let c = self.c;
        let binary = matches!(kind, Some(PickKind::UnityHub) | None);
        let location = if binary {
            Path::new(path)
                .parent()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .into_owned()
        } else {
            path.to_owned()
        };
        let controls = line()
            .gap(px(7.))
            .flex_shrink_0()
            .when(!location.is_empty(), |d| {
                d.child(
                    c.button(
                        SharedString::from(format!("open-{title}")),
                        "",
                        Some(Icon::FolderOpen),
                        Tone::Bare,
                        34.,
                    )
                    .aria_label(self.c.language.message(
                        "settings.open_path",
                        crate::i18n::Values::new().var("title", (title).to_string()),
                    ))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.settings_form_mut()
                            .unwrap()
                            .open_location(location.clone(), !binary);
                        cx.notify();
                    })),
                )
            })
            .child(
                self.button(title, self.c.language.ui("common.change"), None)
                    .aria_label(self.c.language.message(
                        "settings.change_path",
                        crate::i18n::Values::new().var("title", (title).to_string()),
                    ))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(kind) = kind {
                            v.pick_path(kind, cx);
                        } else {
                            v.choose_cli(cx);
                        }
                    })),
            );
        Row::new(
            title,
            if path.is_empty() {
                self.c.language.ui("settings.not_detected")
            } else {
                path
            },
            controls,
        )
    }

    pub(super) fn editors(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> (Div, Vec<Row>) {
        let Self { c, s } = self;
        let screen = v.settings_form().unwrap();
        let syncing = screen.updating_unity_paths();
        let busy = syncing || v.library.preferences.busy;
        let reload = if busy {
            let icon = mark(Icon::RefreshCw, 16., c.accent).when(c.motion, |icon| {
                icon.with_timed_transformation(gpui::TimedTransformation::rotation(
                    std::time::Duration::from_secs(1),
                    gpui::Transformation::default(),
                ))
            });
            line()
                .id("editor-sync")
                .debug_selector(|| "Reloading…".into())
                .gap(px(7.))
                .px(px(6.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.accent)
                .child(icon)
                .child(self.c.language.ui("settings.reloading"))
        } else {
            self.link(self.c.language.ui("settings.reload_hub"), Icon::RefreshCw)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.settings_form_mut().unwrap().reload_unity_from_hub();
                    cx.notify();
                }))
        };
        let actions = line()
            .gap(px(if s.inner <= 530. { 2. } else { 9. }))
            .child(reload)
            .child(
                self.button(
                    "add-editor",
                    self.c.language.ui("common.add_editor"),
                    Some(Icon::Plus),
                )
                .h(px(31.))
                .px(px(10.))
                .when(busy, |d| d.opacity(0.5).unavailable(self.c.language))
                .when(!busy, |d| {
                    d.on_click(cx.listener(|v, _, _, cx| v.pick_path(PickKind::Unity, cx)))
                }),
            );
        let mut editors = vec![];
        for (index, (path, version, hub)) in d.unity_paths.iter().enumerate() {
            let color = if *hub { c.sub } else { c.warning };
            let mut flags = line().flex_shrink_0().justify_between().gap(px(7.)).child(
                div()
                    .rounded(px(6.))
                    .bg(if *hub {
                        c.soft
                    } else {
                        c.card.blend(c.warning.opacity(0.1))
                    })
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .px(px(9.))
                    .py(px(3.))
                    .child(if *hub {
                        "Unity Hub"
                    } else {
                        self.c.language.ui("settings.manual")
                    }),
            );
            if !hub {
                let remove = Confirmation::Remove(path.clone(), version.clone());
                let button = c
                    .button(
                        ("remove-editor", index),
                        "",
                        Some(Icon::Trash2),
                        Tone::BareDanger,
                        32.,
                    )
                    .aria_label(self.c.language.message(
                        "settings.remove_unity",
                        crate::i18n::Values::new().var("version", (version).to_string()),
                    ))
                    .debug_selector(move || format!("remove-editor-{index}"))
                    .when(busy, |d| d.unavailable(self.c.language))
                    .when(!busy, |d| {
                        d.on_click(
                            cx.listener(move |v, _, w, cx| {
                                v.confirm_setting(remove.clone(), w, cx)
                            }),
                        )
                    });
                flags = flags.child(button);
            }
            editors.push(
                Row::new(version, path, flags)
                    .icon(Icon::Box)
                    .stack(380.)
                    .dimmed(syncing),
            );
        }
        if editors.is_empty() && syncing {
            let status = line()
                .id("looking-for-editors")
                .debug_selector(|| "looking-for-editors".into())
                .gap(px(10.))
                .text_color(c.sub)
                .text_size(px(13.5))
                .child(mark(Icon::Box, 18., c.sub))
                .child(self.c.language.ui("settings.looking_for_unity_editors"));
            editors.push(Row::new("", "", status));
        } else if editors.is_empty() {
            editors.push(
                Row::new(
                    self.c.language.ui("settings.no_editors_found"),
                    self.c
                        .language
                        .ui("settings.reload_unity_hub_add_editor_manually"),
                    div(),
                )
                .icon(Icon::Box),
            );
        }
        (actions, editors)
    }
    pub(super) fn hub_options(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        location: Row,
        cx: &mut Context<ProjectsView>,
    ) -> Vec<Row> {
        let mut hub = vec![
            location,
            self.select(
                self.c.language.ui("settings.find_unity_editors"),
                Choice::Hub(d.unity_hub_access_method),
                crate::settings::HUB_ACCESS_METHODS.map(Choice::Hub),
                cx,
            ),
        ];
        if d.unity_hub_access_method == UnityHubAccessMethod::CallCli {
            hub.push(self.path(
                "Unity CLI",
                d.unity_cli.as_deref().unwrap_or_default(),
                None,
                cx,
            ));
            if v.env.config.get().unity_cli_path.is_some() {
                hub.push(
                    Row::new(
                        self.c.language.ui("settings.cli_discovery"),
                        self.c
                            .language
                            .ui("settings.search_system_path_default_installation_locations"),
                        self.button(
                            "auto-cli",
                            self.c.language.ui("settings.use_automatic"),
                            None,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.save_cli(None, cx))),
                    )
                    .stack(380.),
                );
            }
        }
        hub
    }

    fn unity(self, groups: &mut Groups<'_>, d: &SettingsData, cx: &mut Context<ProjectsView>) {
        let v = groups.view;
        let screen = v.settings.as_ref().unwrap();
        let (actions, editors) = self.editors(v, d, cx);
        groups.group(
            Tab::Unity,
            self.c.language.ui("settings.editor_installations"),
            self.c.language.ui("settings.editors_keywords"),
            actions,
            Content::Panel(editors),
            cx,
        );
        let location = self.path("Unity Hub", &d.unity_hub, Some(PickKind::UnityHub), cx);
        let mut hub = self.hub_options(v, d, location, cx);
        hub.push(Row::new(
            self.c.language.ui("settings.hub_installation"),
            if d.unity_hub.is_empty() {
                self.c.language.ui("editors.unity_hub_not_found")
            } else {
                self.c.language.ui("settings.unity_hub_detected")
            },
            self.button(
                "recheck-hub",
                if v.library.preferences.rechecking_hub {
                    self.c.language.ui("common.checking")
                } else {
                    self.c.language.ui("common.recheck")
                },
                Some(Icon::RefreshCw),
            )
            .when(!v.library.preferences.rechecking_hub, |d| {
                d.on_click(cx.listener(|v, _, _, cx| {
                    v.library.preferences.rechecking_hub = true;
                    v.settings.as_mut().unwrap().load();
                    cx.notify();
                }))
            }),
        ));
        groups.group(
            Tab::Unity,
            "Unity Hub",
            self.c.language.ui("settings.discovery_keywords"),
            div(),
            Content::Panel(hub),
            cx,
        );
        let args = match &d.default_unity_arguments {
            None => self.c.language.ui("common.use_unity_defaults").into(),
            Some(args) if args.is_empty() => self
                .c
                .language
                .ui("settings.no_additional_arguments")
                .into(),
            Some(args) => args
                .iter()
                .map(|arg| {
                    if arg.contains(char::is_whitespace) {
                        format!("{arg:?}")
                    } else {
                        arg.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        };
        let names = if d.unity_environment_variables.is_empty() {
            self.c.language.ui("settings.no_overrides").into()
        } else {
            d.unity_environment_variables
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut launch = vec![
            Row::new(
                self.c.language.ui("settings.default_launch_arguments"),
                args,
                self.button(
                    "edit-arguments",
                    self.c.language.ui("common.edit"),
                    Some(Icon::Pencil),
                )
                .aria_label(self.c.language.ui("settings.edit_launch_arguments"))
                .on_click(cx.listener(|v, _, w, cx| v.edit_launch_settings(false, w, cx))),
            ),
            Row::new(
                self.c.language.ui("common.environment_variables"),
                names,
                self.button(
                    "edit-variables",
                    self.c.language.ui("common.edit"),
                    Some(Icon::Pencil),
                )
                .aria_label(self.c.language.ui("settings.edit_environment_variables"))
                .on_click(cx.listener(|v, _, w, cx| v.edit_launch_settings(true, w, cx))),
            ),
        ];
        if screen.is_linux() {
            launch.push(
                self.select(
                    self.c.language.ui("settings.if_libxml2_is_missing"),
                    Choice::Xml(d.libxml2_missing_action),
                    crate::settings::libxml2_action_options(
                        d.libxml2_missing_action,
                        d.libxml2_bundled_available,
                    )
                    .into_iter()
                    .map(Choice::Xml),
                    cx,
                ),
            );
        }
        groups.group(
            Tab::Unity,
            self.c.language.ui("settings.launching_unity"),
            self.c.language.ui("settings.launch_keywords"),
            div(),
            Content::Panel(launch),
            cx,
        );
    }

    fn projects(self, groups: &mut Groups<'_>, d: &SettingsData, cx: &mut Context<ProjectsView>) {
        let v = groups.view;
        let global = v.settings.as_ref().unwrap().global();
        let windows = global.os_type == "WindowsNT";
        let add_warnings = |row: &mut Row, keys: Vec<&'static str>| {
            for key in keys {
                row.hint.push('\n');
                row.hint.push_str(&v.path_warning(key));
            }
        };
        let mut folder = self.path(
            self.c.language.ui("common.default_project_folder"),
            &d.default_project_path,
            Some(PickKind::ProjectDefaultPath),
            cx,
        );
        add_warnings(
            &mut folder,
            project_path_warning_keys(&d.default_project_path, windows, &global.app_data),
        );
        let sync = self.select(
            self.c.language.ui("settings.vcc_project_list_sync"),
            Choice::Sync(d.project_list_sync_mode),
            [
                SyncMode::AskForUser,
                SyncMode::ProjectsUnion,
                SyncMode::TrustLitedb,
            ]
            .map(Choice::Sync),
            cx,
        );
        groups.group(
            Tab::Projects,
            self.c.language.ui("settings.project_folders"),
            self.c.language.ui("settings.folders_keywords"),
            div(),
            Content::Panel(vec![folder, sync]),
            cx,
        );
        let mut backup = self.path(
            self.c.language.ui("settings.backup_location"),
            &d.project_backup_path,
            Some(PickKind::ProjectBackupPath),
            cx,
        );
        add_warnings(
            &mut backup,
            backup_path_warning_keys(&d.project_backup_path, windows, &global.app_data),
        );
        let [format, exclude] = self.backup_options(d, cx);
        groups.group(
            Tab::Projects,
            self.c.language.ui("common.backups"),
            self.c.language.ui("settings.backup_keywords"),
            div(),
            Content::Panel(vec![backup, format, exclude]),
            cx,
        );
    }

    pub(super) fn backup_options(
        self,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> [Row; 2] {
        let formats = crate::settings_surface::BACKUP_FORMATS;
        let format = self.select(
            self.c.language.ui("settings.archive_format"),
            Choice::backup(d),
            formats.map(Choice::Backup),
            cx,
        );
        let exclude = Row::new(
            self.c.language.ui("settings.exclude_vpm_packages"),
            self.c.language.ui("settings.exclude_packages_hint"),
            self.toggle(
                "exclude-packages",
                self.c.language.ui("settings.exclude_vpm_packages"),
                d.exclude_vpm_packages_from_backup,
                cx,
                |v, on, _| {
                    v.settings_form_mut()
                        .unwrap()
                        .set_exclude_vpm_packages_from_backup(on)
                },
            ),
        );
        [format, exclude]
    }
    fn packages(self, groups: &mut Groups<'_>, d: &SettingsData, cx: &mut Context<ProjectsView>) {
        use crate::packages::repositories::{CURATED_REPO_URL, OFFICIAL_REPO_URL};
        let c = self.c;
        let prerelease = Row::new(
            self.c.language.ui("common.show_prereleases"),
            self.c.language.ui("packages.include_betas_hint"),
            self.toggle(
                "show-prerelease",
                self.c.language.ui("common.show_prereleases"),
                d.show_prerelease_packages,
                cx,
                |v, on, _| {
                    v.settings.as_mut().unwrap().set_show_prerelease(on);
                    v.library.invalidate_details();
                },
            ),
        );
        let cache = Row::new(
            self.c.language.ui("settings.download_cache"),
            self.c
                .language
                .ui("settings.remove_downloaded_archives_installed_packages_stay"),
            self.button(
                "clear-cache",
                self.c.language.ui("common.clear_cache"),
                Some(Icon::Trash2),
            )
            .on_click(cx.listener(|v, _, w, cx| v.confirm_setting(Confirmation::Cache, w, cx))),
        )
        .stack(380.);
        groups.group(
            Tab::Packages,
            self.c.language.ui("settings.package_updates"),
            self.c.language.ui("settings.cache_keywords"),
            div(),
            Content::Panel(vec![prerelease, cache]),
            cx,
        );
        let action = div().child(
            self.link(self.c.language.ui("common.repositories"), Icon::ArrowRight)
                .on_click(
                    cx.listener(|v, _, _, cx| v.open_resource(PackagesTab::Repositories, cx)),
                ),
        );
        let notice = self.c.language.ui("settings.built_in_hint");
        let hint = Row::new(
            "",
            "",
            line()
                .items_start()
                .gap(px(9.))
                .text_size(px(13.))
                .text_color(c.sub)
                .child(mark(Icon::FlaskConical, 16., c.warning).mt(px(2.)))
                .child(div().min_w_0().child(notice)),
        );
        let official = Row::new(
            self.c.language.ui("packages.vrchat_official"),
            OFFICIAL_REPO_URL,
            self.toggle(
                "official-repo",
                self.c.language.ui("packages.vrchat_official"),
                d.use_official_repository,
                cx,
                |v, on, _| {
                    v.settings.as_mut().unwrap().set_use_official_repository(on);
                    v.library.invalidate_details();
                },
            ),
        )
        .icon(Icon::BadgeCheck);
        let curated = Row::new(
            self.c.language.ui("packages.vrchat_curated"),
            CURATED_REPO_URL,
            self.toggle(
                "curated-repo",
                self.c.language.ui("packages.vrchat_curated"),
                d.use_curated_repository,
                cx,
                |v, on, _| {
                    v.settings.as_mut().unwrap().set_use_curated_repository(on);
                    v.library.invalidate_details();
                },
            ),
        )
        .icon(Icon::Gem);
        groups.group(
            Tab::Packages,
            self.c.language.ui("settings.built_in_repositories"),
            self.c.language.ui("settings.repository_keywords"),
            action,
            Content::Panel(vec![hint, official, curated]),
            cx,
        );
    }

    pub(super) fn repository_links(
        self,
        both: bool,
        enabled: bool,
        cx: &mut Context<ProjectsView>,
    ) -> Row {
        let schemes = if both {
            self.c.language.ui("setup.link_schemes")
        } else {
            "vcc://"
        };
        Row::new(
            self.c
                .language
                .ui("settings.open_repository_links_with_alcom"),
            self.c.language.message(
                "settings.register_schemes",
                crate::i18n::Values::new().var("schemes", (schemes).to_string()),
            ),
            self.toggle(
                "register-links",
                self.c.language.ui("settings.register_deep_links"),
                enabled,
                cx,
                |v, on, _| {
                    v.settings_form_mut()
                        .unwrap()
                        .set_use_alcom_for_vcc_protocol(on)
                },
            ),
        )
    }

    fn system(self, groups: &mut Groups<'_>, d: &SettingsData, cx: &mut Context<ProjectsView>) {
        let global = groups.view.settings.as_ref().unwrap().global();
        if global.should_install_deep_link {
            let enabled = d.use_alcom_for_vcc_protocol;
            let register = self.repository_links(global.registers_alcom_scheme, enabled, cx);
            let install = Row::new(
                self.c.language.ui("settings.url_handlers"),
                "",
                self.button(
                    "register-now",
                    self.c.language.ui("settings.register_now"),
                    Some(Icon::Link),
                )
                .when(!enabled, |d| d.opacity(0.45).unavailable(self.c.language))
                .when(enabled, |d| {
                    d.on_click(cx.listener(|v, _, _, cx| {
                        v.settings.as_mut().unwrap().register_vcc_scheme_now();
                        cx.notify();
                    }))
                }),
            );
            groups.group(
                Tab::System,
                self.c.language.ui("settings.repository_links"),
                self.c.language.ui("settings.links_keywords"),
                div(),
                Content::Panel(vec![register, install]),
                cx,
            );
        }
        let files = [
            ("settings.json", "settings.json", Icon::ScrollText, false),
            (
                "gui-config.json",
                "vrc-get/gui-config.json",
                Icon::ScrollText,
                false,
            ),
            (
                self.c.language.ui("logs.log_folder"),
                "vrc-get/gui-logs",
                Icon::FolderOpen,
                false,
            ),
            (
                self.c.language.ui("settings.vcc_templates"),
                self.c.language.ui("common.templates"),
                Icon::FolderOpen,
                true,
            ),
        ]
        .into_iter()
        .map(|(name, sub, icon, create)| {
            let path = Path::new(&global.vpm_home_folder)
                .join(sub)
                .to_string_lossy()
                .into_owned();
            Row::new(
                name,
                path.clone(),
                self.c
                    .button(name, "", Some(Icon::ExternalLink), Tone::Bare, 34.)
                    .aria_label(name)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.settings_form_mut()
                            .unwrap()
                            .open_location(path.clone(), create);
                        cx.notify();
                    })),
            )
            .icon(icon)
        })
        .collect();
        groups.group(
            Tab::System,
            self.c.language.ui("settings.files_and_folders"),
            self.c.language.ui("settings.path_keywords"),
            div(),
            Content::Panel(files),
            cx,
        );
    }

    fn about(self, groups: &mut Groups<'_>, d: &SettingsData, cx: &mut Context<ProjectsView>) {
        let global = groups.view.settings.as_ref().unwrap().global();
        let mut updates = vec![];
        let action = if global.check_for_updates {
            div().child(
                self.button(
                    "check-alcom",
                    self.c.language.ui("common.check_for_updates"),
                    Some(Icon::RefreshCw),
                )
                .on_click(cx.listener(|v, _, _, cx| v.check_for_update(cx))),
            )
        } else {
            line()
                .debug_selector(|| "app-updates-disabled".into())
                .gap(px(7.))
                .text_size(px(13.))
                .text_color(self.c.sub)
                .child(mark(Icon::Info, 15., self.c.sub))
                .child(
                    self.c
                        .language
                        .ui("settings.app_updates_disabled_in_this_build"),
                )
        };
        updates.push(
            Row::new(
                "ALCOM",
                self.c.language.message(
                    "settings.version",
                    crate::i18n::Values::new().var("version", (global.version).to_string()),
                ),
                action,
            )
            .icon(Icon::Box)
            .stack(520.),
        );
        if global.check_for_updates {
            updates.push(Row::new(
                self.c.language.ui("settings.receive_beta_updates"),
                self.c.language.ui("settings.beta_hint"),
                self.toggle(
                    "beta-updates",
                    self.c.language.ui("settings.receive_beta_updates"),
                    d.release_channel == "beta",
                    cx,
                    |v, on, _| {
                        v.available_update = None;
                        v.settings.as_mut().unwrap().set_release_channel_beta(on);
                    },
                ),
            ));
        }
        groups.group(
            Tab::About,
            self.c.language.ui("settings.alcom_updates"),
            self.c.language.ui("settings.updates_keywords"),
            div(),
            Content::Panel(updates),
            cx,
        );
        let info = [
            (
                self.c.language.ui("settings.operating_system"),
                global.os_info.as_str(),
            ),
            (
                self.c.language.ui("settings.architecture"),
                global.arch.as_str(),
            ),
            ("WebView", self.c.language.ui("settings.not_used_in_gpui")),
            ("ALCOM", global.version.as_str()),
            (
                self.c.language.ui("settings.commit"),
                global
                    .commit_hash
                    .as_deref()
                    .unwrap_or(self.c.language.ui("common.unknown")),
            ),
        ];
        let details = info
            .map(|(key, value)| format!("{key}  {value}"))
            .join("\n");
        let report = details.clone();
        let copy = div().child(
            self.link(self.c.language.ui("settings.copy_details"), Icon::Copy)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.copy_system_info(details.clone(), cx);
                })),
        );
        let rows = info
            .into_iter()
            .map(|(key, value)| {
                Row::new(
                    key,
                    "",
                    div()
                        .max_w(px(self.s.inner * 0.58))
                        .font_family(crate::i18n::RichStyle::default().mono_family)
                        .text_size(px(13.))
                        .text_color(self.c.sub)
                        .child(value.to_owned()),
                )
                .stack(380.)
            })
            .collect();
        groups.group(
            Tab::About,
            self.c.language.ui("settings.system_information"),
            self.c.language.ui("settings.system_keywords"),
            copy,
            Content::Panel(rows),
            cx,
        );
        let issue = Row::new(
            self.c.language.ui("settings.issue_tracker"),
            self.c
                .language
                .ui("settings.preview_details_can_include_bug_report"),
            self.button(
                "issue",
                self.c.language.ui("common.report_an_issue"),
                Some(Icon::ScrollText),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.confirm_setting(Confirmation::Report(report.clone()), w, cx)
            })),
        )
        .stack(380.);
        let licenses = Row::new(
            self.c.language.ui("settings.open_source_licenses"),
            "",
            self.button(
                "licenses",
                self.c.language.ui("settings.licenses"),
                Some(Icon::BookOpen),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.settings.as_mut().unwrap().licenses_open = true;
                v.library.preferences.license = None;
                cx.notify();
            })),
        );
        groups.group(
            Tab::About,
            self.c.language.ui("settings.help_and_licenses"),
            self.c.language.ui("settings.help_keywords"),
            div(),
            Content::Panel(vec![issue, licenses]),
            cx,
        );
    }

    pub(super) fn licenses(self, v: &ProjectsView, cx: &mut Context<ProjectsView>) -> Div {
        let Self { c, s } = self;
        let active = v.library.preferences.license;
        let mut body = column()
            .id("license-notices")
            .flex_1()
            .min_h_0()
            .pb(px(s.pad))
            .overflow_y_scroll()
            .gap(px(12.));
        for (i, license) in crate::settings::licenses::licenses().iter().enumerate() {
            let open = active == Some(i);
            // Different notices often share a license name and differ only
            // in copyright holders. Identify them before expansion.
            let packages = match license.packages.as_slice() {
                [] => String::new(),
                [one] => one.name.clone(),
                [first, rest @ ..] => format!("{} + {}", first.name, rest.len()),
            };
            let summary = line()
                .id(("license", i))
                .control(format!("{} · {packages}", license.name), c)
                .aria_expanded(open)
                .debug_selector(move || format!("license-{i}"))
                .cursor_pointer()
                .gap(px(10.))
                .p(px(16.))
                .text_size(px(15.))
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
                .child(div().flex_1().min_w_0().child(license.name.clone()))
                .child(
                    div()
                        .max_w(px(s.inner * 0.4))
                        .truncate()
                        .text_color(c.sub)
                        .text_size(px(13.))
                        .child(packages),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.library.preferences.license = (!open).then_some(i);
                    cx.notify();
                }));
            let mut card = column()
                .flex_shrink_0()
                .rounded(px(12.))
                .border_1()
                .border_color(c.border)
                .bg(c.card)
                .child(summary);
            if open {
                let packages = line().flex_wrap().gap(px(8.)).children(
                    license.packages.iter().enumerate().map(|(index, p)| {
                        let url = p.url.clone();
                        div()
                            .id(("notice-package", index))
                            .control(p.name.clone(), c)
                            .role(gpui::Role::Link)
                            .text_size(px(12.5))
                            .cursor_pointer()
                            .text_color(c.accent)
                            .hover(|d| d.underline())
                            .child(format!("{} {}", p.name, p.version))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Err(err) = os::open_that(&url) {
                                    v.push_toast(ToastKind::Error, err.to_string(), cx)
                                }
                            }))
                    }),
                );
                card = card.child(
                    column()
                        .px(px(16.))
                        .pb(px(16.))
                        .gap(px(12.))
                        .child(packages)
                        .child(
                            div()
                                .id(("license-text", i))
                                .max_h(px(310.))
                                .overflow_y_scroll()
                                .rounded(px(8.))
                                .p(px(12.))
                                .text_size(px(13.))
                                .bg(c.field)
                                .font_family(crate::i18n::RichStyle::default().mono_family)
                                .child(license.text.clone()),
                        ),
                );
            }
            body = body.child(card);
        }
        column()
            .flex_1()
            .gap(px(16.))
            .child(
                line().child(
                    self.link(self.c.language.ui("common.settings"), Icon::ArrowLeft)
                        .on_click(cx.listener(|v, _, _, cx| v.settings_tab(Tab::About, cx))),
                ),
            )
            .child(
                div()
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .child(self.c.language.ui("settings.licenses")),
            )
            .child(
                div().text_color(c.sub).child(
                    self.c
                        .language
                        .ui("settings.open_license_see_terms_packages_covers"),
                ),
            )
            .child(body)
    }
}
