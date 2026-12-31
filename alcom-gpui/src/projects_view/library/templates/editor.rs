// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) fn label(text: &'static str, element: impl IntoElement) -> Div {
    column().gap(px(7.)).child(title(text)).child(element)
}
fn section() -> Div {
    column().pt(px(11.)).flex_shrink_0().border_t_1()
}
fn header(text: &'static str, n: usize, c: Palette, button: Stateful<Div>) -> Div {
    line()
        .gap(px(7.))
        .mb(px(6.))
        .child(title(text).text_size(px(14.5)))
        .child(count(n, c))
        .child(div().flex_1())
        .child(button)
}
fn package_label(id: &str, name: &str, c: Palette) -> Div {
    column()
        .flex_1()
        .child(title(name.to_owned()).truncate())
        .child(note(id.to_owned(), c).truncate().text_size(px(11.5)))
}
pub(super) fn summary(
    label: String,
    open: bool,
    contents: &Contents,
    c: Palette,
    cx: &mut Context<ProjectsView>,
    project: bool,
) -> Div {
    column()
        .border_1()
        .border_color(c.border)
        .rounded(px(9.))
        .bg(c.field)
        .overflow_hidden()
        .child(
            line()
                .id("template-contents")
                .control(label.clone(), c)
                .aria_expanded(open)
                .cursor_pointer()
                .min_h(px(42.))
                .px(px(13.))
                .gap(px(8.))
                .text_size(px(13.))
                .hover(move |d| d.bg(c.hover))
                .child(mark(Icon::Package, 16., c.text))
                .child(div().flex_1().truncate().child(label))
                .child(mark(
                    if open {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    15.,
                    c.sub,
                ))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let ws = &mut v.library.templates;
                    if project {
                        ws.preview.expanded = !ws.preview.expanded;
                    } else if let Some(d) = ws.draft_mut() {
                        d.inherited = !d.inherited;
                    }
                    cx.notify();
                })),
        )
        .when(open, |d| {
            d.child(
                cards::contents(contents, c, false, true)
                    .rounded_none()
                    .border_0()
                    .border_t_1(),
            )
        })
}

pub(super) fn unity_ranges(catalog: &Catalog, base: &str) -> Vec<String> {
    data::ranges(
        catalog
            .entries
            .get(base)
            .into_iter()
            .flat_map(|e| e.info.unity_versions.iter())
            .map(|v| {
                v.split(|c: char| c.is_ascii_alphabetic())
                    .next()
                    .unwrap_or(v)
                    .to_owned()
            }),
        true,
    )
}
fn package_ranges(catalog: &Catalog, id: &str) -> Vec<String> {
    data::ranges(
        catalog
            .packages
            .get(id)
            .into_iter()
            .flat_map(|p| p.versions.iter())
            .map(ToString::to_string),
        false,
    )
}
impl ProjectsView {
    pub(super) fn edit_template(
        &mut self,
        id: Option<&str>,
        duplicate: bool,
        cx: &mut Context<Self>,
    ) {
        if self.packages.as_ref().is_none_or(|s| s.template_busy()) {
            return;
        }
        let ws = &mut self.library.templates;
        let Some(catalog) = &ws.catalog else { return };
        let entry = id.and_then(|id| catalog.entries.get(id));
        if id.is_some() && entry.is_none_or(|e| e.definition.is_none()) {
            return;
        }
        let mut draft = Draft::new(entry, duplicate, self.language);
        draft.custom_unity = !unity_ranges(catalog, &draft.base).contains(&draft.unity);
        for (pkg, range) in &draft.packages {
            if !package_ranges(catalog, pkg).contains(range) {
                draft.custom.insert(pkg.clone());
            }
        }
        ws.reset_dialog();
        ws.modal = Some(Modal::Editor(Box::new(draft)));
        ws.focus_input(Field::Name);
        self.library.query_selected = false;
        cx.notify();
    }

    pub(super) fn package_options(&self) -> Vec<(&str, &catalog::Package)> {
        let ws = &self.library.templates;
        let Some(d) = ws.draft() else { return vec![] };
        let needle = d.query.trim().to_lowercase();
        ws.catalog
            .as_ref()
            .unwrap()
            .packages
            .iter()
            .filter(|(id, p)| {
                !d.packages.contains_key(*id)
                    && [id.as_str(), &p.name, &p.source]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&needle))
            })
            .map(|(id, p)| (id.as_str(), p))
            .collect()
    }

    pub(super) fn add_requirement(&mut self, id: String, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        if let Some(d) = ws.draft_mut() {
            d.packages.insert(id, "*".into());
            d.picking = false;
            d.query.clear();
            ws.input = None;
            self.library.query_selected = false;
            cx.notify();
        }
    }

    fn range_control(
        &self,
        id: Option<&str>,
        d: &Draft,
        c: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let catalog = self.library.templates.catalog.as_ref().unwrap();
        let (values, custom, current, any, field) = if let Some(id) = id {
            (
                package_ranges(catalog, id),
                d.custom.contains(id),
                &d.packages[id],
                c.language.ui("templates.any_version"),
                Field::Range(id.into()),
            )
        } else {
            (
                unity_ranges(catalog, &d.base),
                d.custom_unity,
                &d.unity,
                c.language.ui("templates.any_supported_version_title"),
                Field::Unity,
            )
        };
        let caption = |s: &str| {
            if s == "*" {
                any.to_string()
            } else {
                s.to_string()
            }
        };
        let text = if custom {
            c.language.ui("templates.custom_range").to_string()
        } else {
            caption(current)
        };
        let mut choices = values
            .into_iter()
            .map(|v| Selection::new(caption(&v), Action::Range(id.map(str::to_owned), Some(v))))
            .collect::<Vec<_>>();
        choices.push(Selection::new(
            c.language.ui("templates.custom_range"),
            Action::Range(id.map(str::to_owned), None),
        ));
        column()
            .gap(px(5.))
            .child(self.select_control(
                format!("pick-{field:?}"),
                text,
                choices,
                id.is_some(),
                c,
                cx,
            ))
            .when(custom, |d| {
                d.child(self.template_field(
                    field,
                    if id.is_some() { "^1.2.0" } else { ">=2022.3.6" },
                    c,
                    w,
                    cx,
                ))
            })
    }

    fn editor_packages(&self, d: &Draft, c: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let narrow = w.viewport_size().width < px(500.);
        let button = c
            .button(
                "add-requirement",
                if d.picking {
                    c.language.ui("common.done")
                } else {
                    c.language.ui("common.add_package")
                },
                None,
                Tone::Bare,
                29.,
            )
            .debug_selector(|| "add-requirement".into())
            .text_color(c.accent)
            .px(px(7.))
            .text_size(px(12.5))
            .flex_row_reverse()
            .child(mark(
                if d.picking { Icon::Check } else { Icon::Plus },
                15.,
                c.accent,
            ))
            .on_click(cx.listener(|v, _, _, cx| {
                let ws = &mut v.library.templates;
                if let Some(d) = ws.draft_mut() {
                    d.picking = !d.picking;
                    if d.picking {
                        ws.focus_input(Field::Search);
                        if ws.catalog_task.is_none()
                            && let Some(version) = ws.version
                        {
                            let store = v.packages.as_ref().unwrap().templates_state().clone();
                            v.load_template_catalog(store, version, true, cx);
                        }
                    } else {
                        ws.input = None;
                    }
                }
                v.library.query_selected = false;
                cx.notify();
            }));
        let mut body = section().border_color(c.border).child(header(
            c.language.ui("templates.vpm_packages"),
            d.packages.len(),
            c,
            button,
        ));
        if d.picking {
            let ids = self
                .package_options()
                .into_iter()
                .map(|(id, _)| id.to_owned())
                .collect::<Vec<_>>();
            let search = body.child(self.template_field(
                Field::Search,
                c.language.ui("templates.search_by_name_or_id"),
                c,
                w,
                cx,
            ));
            if ids.is_empty() {
                let message = if self.library.templates.catalog_task.is_some() {
                    c.language.ui("templates.loading_package_sources")
                } else {
                    c.language
                        .ui("templates.no_matching_packages_in_active_sources")
                };
                return search.child(note(message, c).py(px(10.)));
            }
            let catalog = self.library.templates.catalog.as_ref().unwrap().clone();
            let height = px((ids.len() as f32 * 52.).min(215.));
            let results = gpui::uniform_list(
                "template-options",
                ids.len(),
                cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|index| {
                            let target = ids[index].clone();
                            let id = target.as_str();
                            let pkg = &catalog.packages[id];
                            line()
                                .id(SharedString::from(target.clone()))
                                .control(
                                    c.language.message(
                                        "templates.add_named",
                                        crate::i18n::Values::new()
                                            .var("name", (pkg.name).to_string()),
                                    ),
                                    c,
                                )
                                .w_full()
                                .cursor_pointer()
                                .gap(px(10.))
                                .rounded(px(7.))
                                .px(px(10.))
                                .h(px(52.))
                                .flex_shrink_0()
                                .hover(move |d| d.bg(c.wash))
                                .when(!narrow, |d| d.child(style::package_glyph(id, c, true)))
                                .child(package_label(id, &pkg.name, c))
                                .child(
                                    note(
                                        pkg.versions
                                            .first()
                                            .map(ToString::to_string)
                                            .unwrap_or_default(),
                                        c,
                                    )
                                    .truncate()
                                    .max_w(px(110.)),
                                )
                                .child(mark(Icon::Plus, 15., c.accent))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.add_requirement(target.clone(), cx)
                                }))
                        })
                        .collect()
                }),
            )
            .w_full()
            .h(height)
            .mt(px(6.));
            return search.child(results);
        }
        if d.packages.is_empty() {
            return body.child(note(
                c.language
                    .ui("templates.choose_packages_install_alongside_base_template"),
                c,
            ));
        }
        let catalog = self.library.templates.catalog.as_ref().unwrap();
        for (i, id) in d.packages.keys().enumerate() {
            let name = catalog.packages.get(id).map_or(id, |p| &p.name);
            let remove = id.clone();
            body = body.child(
                line()
                    .py(px(8.))
                    .gap(px(if narrow { 6. } else { 10. }))
                    .when(!narrow, |d| d.child(style::package_glyph(id, c, true)))
                    .child(package_label(id, name, c))
                    .child(
                        self.range_control(Some(id), d, c, w, cx)
                            .w(px(if narrow { 110. } else { 144. }))
                            .flex_shrink_0(),
                    )
                    .child(
                        c.button(("drop-requirement", i), "", Some(Icon::X), Tone::Bare, 30.)
                            .aria_label(c.language.message(
                                "templates.remove_requirement",
                                crate::i18n::Values::new().var("number", (i + 1).to_string()),
                            ))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                let ws = &mut v.library.templates;
                                if let Some(d) = ws.draft_mut() {
                                    d.packages.shift_remove(&remove);
                                    d.custom.remove(&remove);
                                    if ws.input == Some(Field::Range(remove.clone())) {
                                        ws.input = None;
                                    }
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        body
    }

    fn editor_files(&self, d: &Draft, c: Palette, cx: &mut Context<Self>) -> Div {
        let button = c
            .button(
                "choose-unity-files",
                c.language.ui("common.choose_files"),
                None,
                Tone::Bare,
                29.,
            )
            .debug_selector(|| "choose-unity-files".into())
            .text_color(c.accent)
            .px(px(7.))
            .text_size(px(12.5))
            .flex_row_reverse()
            .child(mark(Icon::FolderOpen, 15., c.accent))
            .on_click(cx.listener(|v, _, _, cx| v.pick_template_files(true, cx)));
        let mut body = section().border_color(c.border).child(header(
            c.language.ui("templates.unity_files"),
            d.files.len(),
            c,
            button,
        ));
        if d.files.is_empty() {
            return body.child(note(
                c.language
                    .ui("templates.optionally_import_local_unitypackage_files_into"),
                c,
            ));
        }
        let original =
            d.id.as_ref()
                .and_then(|id| self.library.templates.catalog.as_ref()?.entries.get(id));
        for (i, file) in d.files.iter().enumerate() {
            let missing = original.is_some_and(|e| e.contents.missing.contains(file));
            body = body.child(
                line()
                    .gap(px(10.))
                    .py(px(8.))
                    .child(mark(Icon::Archive, 17., c.warning))
                    .child(
                        column()
                            .flex_1()
                            .child(title(file_name(file)).truncate())
                            .child(
                                note(
                                    if missing {
                                        c.language.ui("templates.missing_file").into()
                                    } else {
                                        file.display().to_string()
                                    },
                                    c,
                                )
                                .text_size(px(11.5))
                                .truncate()
                                .when(missing, |d| d.text_color(c.warning)),
                            ),
                    )
                    .child(
                        c.button(("remove-unity-file", i), "", Some(Icon::X), Tone::Bare, 30.)
                            .aria_label(c.language.message(
                                "templates.remove_unity_package",
                                crate::i18n::Values::new().var("number", (i + 1).to_string()),
                            ))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(d) = v.library.templates.draft_mut() {
                                    d.files.remove(i);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        body
    }

    pub(super) fn editor_form(
        &self,
        d: &Draft,
        dialog: &mut ResourceDialog,
        c: Palette,
        s: Size,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        dialog.width = 592.;
        dialog.title = if d.duplicate {
            c.language.ui("templates.duplicate_template")
        } else if d.id.is_some() {
            c.language.ui("templates.edit_template")
        } else {
            c.language.ui("templates.create_template")
        };
        let catalog = self.library.templates.catalog.as_ref().unwrap();
        let favorites = self
            .packages
            .as_ref()
            .unwrap()
            .creation_load_state()
            .data()
            .unwrap()
            .favorite_templates();
        let mut bases = catalog.bases(d.id.as_deref());
        bases.sort_by_key(|e| !favorites.contains(&e.info.id));
        let caption = |e: &Entry| {
            format!(
                "{}{}",
                if favorites.contains(&e.info.id) {
                    "★ "
                } else {
                    ""
                },
                e.info.display_name
            )
        };
        let base = bases.iter().find(|e| e.info.id == d.base).copied();
        let choices = bases
            .iter()
            .map(|e| {
                Selection::new(caption(e), Action::Base(e.info.id.clone()))
                    .disabled(e.info.unity_versions.is_empty())
            })
            .collect();
        let small = w.viewport_size().width < px(500.);
        let options = if small {
            column()
        } else {
            line().items_start()
        };
        let options = options
            .gap(px(14.))
            .child(
                label(
                    c.language.ui("templates.base_template"),
                    self.select_control(
                        "select-base",
                        base.map(caption)
                            .unwrap_or_else(|| c.language.ui("templates.choose_a_new_base").into()),
                        choices,
                        false,
                        c,
                        cx,
                    )
                    .debug_selector(|| "template-base".into()),
                )
                .when(!small, |d| d.w(gpui::relative(0.535))),
            )
            .child(
                label(
                    c.language.ui("common.unity_version"),
                    self.range_control(None, d, c, w, cx),
                )
                .when(!small, |d| d.flex_1()),
            );
        let versions = d.versions(catalog);
        let error = d.error(catalog);
        let warning = error
            .map(str::to_owned)
            .or_else(|| base.and_then(|b| b.error.clone()))
            .or_else(|| {
                d.packages
                    .iter()
                    .find_map(|(id, r)| catalog.requirement_warning(id, &r.parse().ok()?))
            })
            .or_else(|| {
                (!d.files.is_empty()).then(|| c.language.ui("templates.export_hint").to_owned())
            });
        dialog.body = column()
            .gap(px(14.))
            .child(label(
                c.language.ui("templates.template_name"),
                self.template_field(
                    Field::Name,
                    c.language.ui("templates.my_template"),
                    c,
                    w,
                    cx,
                ),
            ))
            .child(options)
            .when(!versions.is_empty(), |el| {
                el.child(
                    note(format!("Unity {}", versions.join(" · ")), c)
                        .text_size(px(12.))
                        .mt(px(-7.)),
                )
            })
            .when_some(base.filter(|b| !b.contents.empty()), |el, b| {
                el.child(summary(
                    c.language.message(
                        "templates.inherited_contents",
                        crate::i18n::Values::new()
                            .var("items", (b.contents.count(c.language)).to_string())
                            .var("name", (b.info.display_name).to_string()),
                    ),
                    d.inherited,
                    &b.contents,
                    c,
                    cx,
                    false,
                ))
            })
            .child(self.editor_packages(d, c, w, cx))
            .child(self.editor_files(d, c, cx))
            .when_some(warning, |el, message| {
                el.child(note(message, c).text_color(c.warning))
            });
        let valid = error.is_none() && !d.name.trim().is_empty();
        dialog.buttons.push(
            c.button(
                "save-template",
                c.language.ui("templates.save_template"),
                None,
                Tone::Primary,
                s.control,
            )
            .when(!valid, |b| b.opacity(0.45).unavailable(c.language))
            .when(valid, |b| {
                b.on_click(cx.listener(|v, _, _, cx| v.save_draft(cx)))
            }),
        );
    }
}
