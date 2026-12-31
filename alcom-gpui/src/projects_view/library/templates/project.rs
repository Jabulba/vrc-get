// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects::{
    create::CreateProjectDialogState,
    dialogs::{CopyHintColor, copy_name_hint},
};

#[derive(Default)]
pub(super) struct Preview {
    pub expanded: bool,
    pub result: Option<Result<Contents, String>>,
    pub task: Option<gpui::Task<()>>,
}

fn caption(e: &Entry, favorites: &[String], lang: crate::i18n::Language) -> String {
    let category = match e.category() {
        Category::Builtin => lang.ui("common.built_in"),
        Category::Alcom => lang.ui("common.custom"),
        Category::Vcc => "VCC",
    };
    format!(
        "{}{} · {category}{}",
        if favorites.contains(&e.info.id) {
            "★ "
        } else {
            ""
        },
        e.info.display_name,
        if e.usable() {
            ""
        } else {
            lang.ui("templates.unavailable")
        }
    )
}

fn preferred(e: &Entry, catalog: &Catalog) -> String {
    let versions = &e.info.unity_versions;
    versions
        .iter()
        .find(|v| catalog.installed.contains(v))
        .or_else(|| versions.first())
        .cloned()
        .unwrap_or_default()
}

impl ProjectsView {
    pub(in crate::projects_view) fn start_template_project(
        &mut self,
        info: TauriProjectCreationInformation,
        store: Arc<TemplatesState>,
        requested: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.templates;
        ws.reset_dialog();
        let version = info.templates_version();
        let preferred = requested
            .or_else(|| info.last_used_template().map(str::to_owned))
            .or_else(|| info.favorite_templates().first().cloned());
        let mut state = create::initial_state(info, store.clone());
        if let Some(id) = preferred {
            state.template_id = id;
        }
        state.name_raw.clear();
        // Choose an installed editor once the same catalog is available.
        state.unity_version.clear();
        self.library.query_selected = false;
        ws.focus_input(Field::Project);
        self.dialog = Some(ProjectDialog::Create(state));
        self.ensure_catalog(store, version, cx);
        self.prepare_project_preview(cx);
        self.schedule_name_check(cx);
    }

    pub(super) fn change_project_template(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(ProjectDialog::Create(s)) = &mut self.dialog {
            s.template_id = id;
            s.unity_version.clear();
            self.prepare_project_preview(cx);
        }
    }

    pub(super) fn prepare_project_preview(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Create(s)) = &mut self.dialog else {
            return;
        };
        let ws = &mut self.library.templates;
        let Some(catalog) = &ws.catalog else {
            return;
        };
        let selected = catalog
            .entries
            .get(&s.template_id)
            .filter(|e| e.usable())
            .or_else(|| catalog.entries.values().find(|e| e.usable()));
        let Some(e) = selected else {
            ws.preview.result = Some(Err(self
                .language
                .ui("projects.no_templates_are_available_check_package")
                .into()));
            return;
        };
        s.template_id = e.info.id.clone();
        if !e.info.unity_versions.contains(&s.unity_version) {
            s.unity_version = preferred(e, catalog);
        }
        ws.preview.result = None;
        let mut files = e.contents.files.clone();
        let order = e
            .contents
            .packages
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i))
            .collect::<HashMap<_, _>>();
        let job = self.env.tokio.spawn(catalog::preview(
            self.env.clone(),
            s.templates_state.clone(),
            s.info.templates_version(),
            s.template_id.clone(),
            s.unity_version.clone(),
        ));
        // Dropping the previous GPUI task disconnects its completion when the
        // user selects a different template or editor during resolution.
        ws.preview.task = Some(cx.spawn(async move |view, cx| {
            let result = job
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
                .map_err(|e| e.to_string())
                .map(|mut contents| {
                    contents.files.append(&mut files);
                    contents
                        .packages
                        .sort_by_key(|p| order.get(&p.id).copied().unwrap_or(usize::MAX));
                    contents
                });
            let _ = view.update(cx, |v, cx| {
                let preview = &mut v.library.templates.preview;
                preview.result = Some(result);
                preview.task = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn can_create_template_project(&self, s: &CreateProjectDialogState) -> bool {
        matches!(s.phase, CreatePhase::Entering)
            && !s.name_raw.trim().is_empty()
            && s.location.is_absolute()
            && crate::projects::dialogs::valid_project_name(&s.check)
            && matches!(self.library.templates.preview.result, Some(Ok(_)))
    }

    pub(super) fn submit_new_project(&mut self, cx: &mut Context<Self>) {
        if let Some(ProjectDialog::Create(s)) = &self.dialog
            && self.can_create_template_project(s)
        {
            self.library.templates.input = None;
            self.create_create(cx);
        }
    }

    pub(super) fn new_project_form(
        &self,
        dialog: &mut ResourceDialog,
        c: Palette,
        s: Size,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ProjectDialog::Create(state)) = &self.dialog else {
            return;
        };
        dialog.title = c.language.ui("common.new_project");
        match &state.phase {
            CreatePhase::Creating(_) => {
                dialog.locked = true;
                dialog.body = note(
                    c.language
                        .ui("projects.creating_unity_project_installing_packages"),
                    c,
                );
                return;
            }
            CreatePhase::MissingUnityPackages { paths } => {
                dialog.title = c.language.ui("projects.missing_unity_files");
                dialog.cancel = c.language.ui("common.close");
                dialog.body = column()
                    .gap(px(10.))
                    .child(
                        c.language
                            .ui("projects.replace_remove_these_files_edit_template"),
                    )
                    .children(paths.iter().map(|path| note(path.clone(), c)));
                return;
            }
            CreatePhase::Entering => {}
        }
        let ws = &self.library.templates;
        let Some(catalog) = &ws.catalog else {
            dialog.body = note(
                ws.error
                    .as_deref()
                    .unwrap_or(c.language.ui("projects.loading_templates"))
                    .to_owned(),
                c,
            );
            return;
        };
        let favorites = state.info.favorite_templates();
        let mut options = catalog.entries.values().collect::<Vec<_>>();
        options.sort_by_key(|e| !favorites.contains(&e.info.id));
        let choices = options
            .iter()
            .map(|e| {
                Selection::new(
                    caption(e, favorites, c.language),
                    Action::Template(e.info.id.clone()),
                )
                .disabled(!e.usable())
            })
            .collect();
        let entry = catalog.entries.get(&state.template_id);
        let template = entry
            .map(|e| caption(e, favorites, c.language))
            .unwrap_or_else(|| c.language.ui("projects.choose_a_template").into());
        let versions = entry
            .map(|e| e.info.unity_versions.as_slice())
            .unwrap_or_default();
        let installed = catalog.installed.contains(&state.unity_version);
        let versions_menu = if versions.len() <= 1 {
            vec![]
        } else {
            versions
                .iter()
                .map(|v| {
                    Selection::new(
                        if catalog.installed.contains(v) {
                            v.clone()
                        } else {
                            c.language.message(
                                "projects.not_installed",
                                crate::i18n::Values::new().var("version", (v).to_string()),
                            )
                        },
                        Action::Unity(v.clone()),
                    )
                })
                .collect()
        };
        let hint = if !installed {
            Some(
                c.language
                    .ui("projects.install_editor_before_opening_project"),
            )
        } else if versions.len() == 1 {
            Some(
                c.language
                    .ui("projects.this_template_specifies_the_editor_version"),
            )
        } else {
            None
        };
        let preview = match &ws.preview.result {
            Some(Ok(contents)) => editor::summary(
                contents.count(c.language),
                ws.preview.expanded,
                contents,
                c,
                cx,
                true,
            ),
            Some(Err(err)) => column()
                .gap(px(6.))
                .child(note(err.clone(), c).text_color(c.warning))
                .child(
                    c.button(
                        "retry-resolution",
                        c.language.ui("common.retry"),
                        Some(Icon::RefreshCw),
                        Tone::Solid,
                        30.,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.prepare_project_preview(cx))),
                ),
            None => note(c.language.ui("projects.resolving_packages"), c),
        };
        let recent = create::location_items(
            &state.last_picked_location.to_string_lossy(),
            state.info.recent_project_locations(),
        );
        let folder = line()
            .gap(px(7.))
            .child(column().flex_1().child(self.template_field(
                Field::Location,
                c.language.ui("projects.project_location"),
                c,
                w,
                cx,
            )))
            .when(recent.len() > 1, |d| {
                d.child(
                    c.button(
                        "recent-locations",
                        "",
                        Some(Icon::ChevronDown),
                        Tone::Solid,
                        38.,
                    )
                    .aria_label(c.language.ui("projects.recent_locations"))
                    .on_click(cx.listener(
                        move |v, e: &gpui::ClickEvent, w, cx| {
                            let choices = recent
                                .iter()
                                .map(|p| Selection::new(p.clone(), Action::Location(p.clone())))
                                .collect();
                            v.open_template_menu(
                                std::rc::Rc::new(choices),
                                e.position(),
                                false,
                                w,
                                cx,
                            );
                        },
                    )),
                )
            })
            .child(
                c.button(
                    "select-location",
                    "",
                    Some(Icon::FolderOpen),
                    Tone::Solid,
                    38.,
                )
                .aria_label(c.language.ui("projects.select_project_location"))
                .on_click(cx.listener(|v, _, _, cx| v.create_pick_location(cx))),
            );
        let name = state.name_raw.trim();
        let error = if !state.location.is_absolute() {
            Some(
                c.language
                    .ui("projects.enter_an_absolute_folder_path")
                    .to_owned(),
            )
        } else if name.is_empty() {
            None
        } else {
            copy_name_hint(&state.check)
                .filter(|(color, _)| *color != CopyHintColor::Success)
                .map(|(_, key)| self.tr(key).to_string())
        };
        let destination = line()
            .bg(c.field)
            .rounded(px(9.))
            .border_1()
            .border_color(c.border)
            .p(px(13.))
            .gap(px(11.))
            .child(mark(Icon::Folder, 19., c.accent))
            .child(
                column()
                    .flex_1()
                    .child(title(c.language.ui("common.project_folder")))
                    .child(note(state.location.join(name).display().to_string(), c))
                    .when_some(error, |d, msg| d.child(note(msg, c).text_color(c.warning))),
            );
        dialog.body = column()
            .gap(px(16.))
            .child(editor::label(
                c.language.ui("common.project_name"),
                self.template_field(
                    Field::Project,
                    c.language.ui("projects.my_new_project"),
                    c,
                    w,
                    cx,
                ),
            ))
            .child(editor::label(
                c.language.ui("common.template"),
                self.select_control("project-template", template, choices, false, c, cx),
            ))
            .child(
                editor::label(
                    c.language.ui("common.unity_version"),
                    self.select_control(
                        "project-unity",
                        state.unity_version.clone(),
                        versions_menu,
                        false,
                        c,
                        cx,
                    ),
                )
                .when_some(hint, |d, msg| d.child(note(msg, c))),
            )
            .child(preview)
            .child(editor::label(c.language.ui("common.location"), folder))
            .child(destination);
        let enabled = self.can_create_template_project(state);
        dialog.buttons.push(
            c.button(
                "create-template-project",
                c.language.ui("common.create_project"),
                None,
                Tone::Primary,
                s.control,
            )
            .when(!enabled, |d| d.opacity(0.45).unavailable(c.language))
            .when(enabled, |d| {
                d.on_click(cx.listener(|v, _, _, cx| v.submit_new_project(cx)))
            }),
        );
    }
}
