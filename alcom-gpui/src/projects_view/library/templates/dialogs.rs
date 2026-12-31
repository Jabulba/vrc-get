// SPDX-License-Identifier: MPL-2.0

use super::*;

impl ProjectsView {
    pub(in crate::projects_view::library) fn dismiss_template(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.templates;
        if ws.work.is_some() && !matches!(ws.modal, Some(Modal::Reading)) {
            return;
        }
        if let Some(ProjectDialog::Create(state)) = &self.dialog {
            if matches!(state.phase, CreatePhase::Creating(_)) {
                return;
            }
            self.dialog = None;
        }
        ws.reset_dialog();
        self.library.query_selected = false;
        w.blur(cx);
        cx.notify();
    }

    fn reload_templates(&mut self, expand: Option<String>, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        ws.reset_dialog();
        ws.expand(expand);
        ws.favorites = false;
        self.library.query_selected = false;
        if let Some(screen) = self.packages.as_mut() {
            screen.set_search(String::new());
            screen.load_creation();
        }
        cx.notify();
    }

    pub(super) fn template_job<T: Send + 'static>(
        &mut self,
        job: impl Future<Output = anyhow::Result<T>> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let job = self.env.tokio.spawn(job);
        self.library.templates.work = Some(cx.spawn(async move |view, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = view.update(cx, |v, cx| {
                v.library.templates.work = None;
                match result {
                    Ok(value) => done(v, value, cx),
                    Err(error) => {
                        if matches!(v.library.templates.modal, Some(Modal::Reading)) {
                            v.library.templates.reset_dialog();
                        }
                        v.push_toast(ToastKind::Error, error.to_string(), cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn pick_template_files(&mut self, unity: bool, cx: &mut Context<Self>) {
        if self.library.templates.work.is_some() {
            return;
        }
        if !unity {
            self.library.templates.modal = Some(Modal::Reading);
        }
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        };
        self.library.templates.work = Some(cx.spawn(async move |view, cx| {
            let result = prompt_and_parse(cx, options, keep_paths).await;
            let _ = view.update(cx, |v, cx| {
                let ws = &mut v.library.templates;
                ws.work = None;
                cx.notify();
                let paths = match result {
                    PickerOutcome::Selected(paths) if !paths.is_empty() => paths,
                    other => {
                        if !unity {
                            ws.reset_dialog();
                        }
                        if let PickerOutcome::Failed(e) = other {
                            v.push_toast(ToastKind::Error, e.to_string(), cx);
                        }
                        return;
                    }
                };
                if unity {
                    let Some(d) = ws.draft_mut() else { return };
                    let mut skipped = false;
                    for path in paths {
                        if path.to_str().is_none()
                            || !path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("unitypackage"))
                        {
                            skipped = true;
                            continue;
                        }
                        if !d.files.contains(&path) {
                            d.files.push(path);
                        }
                    }
                    if skipped {
                        v.push_toast(ToastKind::Error, "Choose .unitypackage files.", cx);
                    }
                } else {
                    v.queue_template_import(paths, cx);
                }
            });
        }));
        cx.notify();
    }

    pub(in crate::projects_view::library) fn queue_template_import(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.templates;
        ws.menu = None;
        ws.modal = Some(Modal::Reading);
        ws.pending_import = Some(paths);
        cx.notify();
    }

    // A file open can be the first visit to Templates. Wait for the local
    // catalog so replacements are identified before anything is selected.
    pub(super) fn review_pending_templates(&mut self, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        if ws.pending_import.is_none() {
            return;
        }
        let screen = self.packages.as_ref().unwrap();
        if ws.error.is_some() || matches!(screen.creation_load_state(), TabLoad::Failed(_)) {
            ws.reset_dialog();
            self.push_toast(
                ToastKind::Error,
                "Could not load templates to check for replacements.",
                cx,
            );
            return;
        }
        if screen.template_busy() {
            return;
        }
        let Some(catalog) = ws.catalog.clone() else {
            return;
        };
        let paths = ws.pending_import.take().unwrap();
        let env = self.env.clone();
        self.template_job(
            async move { Ok(data::review_import(env, paths, catalog).await) },
            |v, choices, _| {
                v.library.templates.modal = Some(Modal::Import(choices));
            },
            cx,
        );
    }

    fn apply_import(&mut self, cx: &mut Context<Self>) {
        let ws = &self.library.templates;
        let Some(Modal::Import(items)) = &ws.modal else {
            return;
        };
        if ws.work.is_some() || !items.iter().any(|t| t.selected) {
            return;
        }
        let env = self.env.clone();
        self.template_job(
            data::import_selected(env, items.clone()),
            |v, (n, id), cx| {
                v.reload_templates(id, cx);
                v.push_toast(
                    ToastKind::Success,
                    format!("Imported {n} template{}", if n == 1 { "" } else { "s" }),
                    cx,
                );
            },
            cx,
        );
    }

    pub(super) fn export_template(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(screen) = self.packages.as_ref() else {
            return;
        };
        match alcom_core::operations::templates::prepare_template_export(
            screen.templates_state(),
            &self.env.io,
            id,
        ) {
            Ok((_, path)) => {
                self.library.templates.modal = Some(Modal::Reading);
                self.template_job(
                    data::prepare_export(path),
                    |v, out, _| v.library.templates.modal = Some(Modal::Export(out)),
                    cx,
                );
            }
            Err(e) => self.push_thrown_error(e, cx),
        }
    }
    fn save_export(&mut self, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        let Some(Modal::Export(export)) = &ws.modal else {
            return;
        };
        let name = export.name.clone();
        let data = export.bytes.clone();
        let directory = self.env.io.resolve(Path::new(""));
        ws.work = Some(cx.spawn(async move |view, cx| {
            let picked = cx.update(|app| app.prompt_for_new_path(&directory, Some(&name)));
            let outcome = picked.await;
            let _ = view.update(cx, |v, cx| {
                v.library.templates.work = None;
                match outcome {
                    Ok(Ok(Some(path))) => v.template_job(
                        async move {
                            tokio::fs::write(path, &data).await?;
                            Ok(())
                        },
                        |v, _, cx| {
                            v.library.templates.reset_dialog();
                            v.push_toast(ToastKind::Success, "Template exported", cx);
                        },
                        cx,
                    ),
                    Ok(Err(e)) => v.push_toast(ToastKind::Error, e.to_string(), cx),
                    _ => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(in crate::projects_view) fn template_dialog(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.template_modal_open() {
            return None;
        }
        let ws = &mut self.library.templates;
        let focus = ws.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        if ws.menu.is_none() {
            if ws.pending_focus
                && let Some(field) = ws.input.as_ref()
            {
                ws.pending_focus = false;
                ws.input_handle(field, cx).focus(window, cx);
            } else if let Some((field, _)) = ws
                .fields
                .get_mut()
                .iter()
                .find(|(_, h)| h.is_focused(window))
            {
                ws.input = Some(field.clone());
            } else if !focus.contains_focused(window, cx) {
                focus.focus(window, cx);
            }
        }
        let mut modal = ResourceDialog {
            title: "Templates",
            focus,
            width: 548.,
            locked: ws.work.is_some(),
            cancel: "Cancel",
            body: div(),
            buttons: vec![],
        };
        let ws = &self.library.templates;
        match &ws.modal {
            Some(Modal::Editor(d)) => self.editor_form(d, &mut modal, c, s, window, cx),
            Some(Modal::Reading) => {
                modal.title = "Reading templates";
                modal.body = note("Checking template files…", c);
                modal.locked = false;
            }
            Some(Modal::Import(items)) => {
                modal.title = "Import templates";
                let n = items.iter().filter(|t| t.selected).count();
                let replace = items
                    .iter()
                    .filter(|t| t.selected)
                    .all(|t| t.existing.is_some());
                let action = if n == 0 {
                    "Import templates".into()
                } else {
                    format!(
                        "{} {n} template{}",
                        if replace { "Replace" } else { "Import" },
                        if n == 1 { "" } else { "s" }
                    )
                };
                modal.body = self.import_choices(items, c, window, cx);
                modal.buttons.push(
                    c.button(
                        "apply-template-import",
                        action,
                        None,
                        Tone::Primary,
                        s.control,
                    )
                    .debug_selector(|| "apply-template-import".into())
                    .when(n == 0, |d| d.opacity(0.45).unavailable())
                    .when(n > 0, |d| {
                        d.on_click(cx.listener(|v, _, _, cx| v.apply_import(cx)))
                    }),
                );
            }
            Some(Modal::Export(export)) => {
                modal.title = "Export template";
                modal.cancel = "Close";
                modal.body = column()
                    .gap(px(12.))
                    .child(title(export.name.clone()))
                    .child(
                        column()
                            .id("template-json")
                            .border_1()
                            .border_color(c.border)
                            .rounded(px(8.))
                            .p(px(11.))
                            .bg(c.field)
                            .font_family(crate::i18n::RichStyle::default().mono_family)
                            .text_size(px(12.5))
                            .line_height(px(19.))
                            .overflow_scroll()
                            .h(px(270.))
                            .child(export.json.clone()),
                    )
                    .child(note(
                        "The recipient needs the same base template and package sources.",
                        c,
                    ));
                modal.buttons.push(
                    c.button(
                        "copy-template-json",
                        "Copy JSON",
                        None,
                        Tone::Solid,
                        s.control,
                    )
                    .on_click(cx.listener(|v, _, w, cx| {
                        if let Some(Modal::Export(export)) = &v.library.templates.modal {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                export.json.clone(),
                            ));
                            v.dismiss_template(w, cx);
                            v.push_toast(ToastKind::Success, "Template JSON copied", cx);
                        }
                    })),
                );
                modal.buttons.push(
                    c.button(
                        "save-template-file",
                        "Save file",
                        None,
                        Tone::Primary,
                        s.control,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.save_export(cx))),
                );
            }
            Some(Modal::Remove(id)) => {
                let catalog = ws.catalog.as_ref()?;
                let item = catalog.entries.get(id)?;
                let children = catalog
                    .entries
                    .values()
                    .filter(|e| e.definition.as_ref().is_some_and(|d| &d.base == id))
                    .map(|e| e.info.display_name.as_str())
                    .collect::<Vec<_>>();
                modal.title = "Remove template?";
                modal.width = 464.;
                let name = item.info.display_name.clone();
                let id = id.clone();
                let question = format!(
                    "Remove {name} from Templates and New project? Existing projects will stay intact."
                );
                modal.body = column()
                    .gap(px(14.))
                    .text_color(c.sub)
                    .child(question)
                    .when(!children.is_empty(), |d| {
                        let names = children.join(", ");
                        let warning =
                            format!("Choose a new base for {names} before using them again.");
                        d.child(note(warning, c).text_color(c.warning))
                    });
                modal.buttons.push(
                    c.button(
                        "remove-template",
                        "Remove template",
                        None,
                        Tone::Danger,
                        s.control,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.dismiss_template(w, cx);
                        let screen = v.packages.as_mut().unwrap();
                        screen.open_remove_template(name.clone(), id.clone());
                        screen.confirm_remove_template();
                        if v.library.templates.expanded.as_ref() == Some(&id) {
                            v.library.templates.expanded = None;
                        }
                    })),
                );
            }
            None => self.new_project_form(&mut modal, c, s, window, cx),
        }
        if modal.locked && ws.work.is_some() {
            let status = match ws.modal {
                Some(Modal::Export(_)) => "Exporting template…",
                Some(Modal::Import(_)) => "Importing templates…",
                _ => "Updating template…",
            };
            modal.body = note(status, c);
        }
        self.resource_dialog(modal, c, s, window, cx)
    }

    fn import_choices(
        &self,
        items: &[Candidate],
        c: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = panel(c);
        let catalog = self.library.templates.catalog.as_ref().unwrap();
        for (index, item) in items.iter().enumerate() {
            let base = catalog.entries.get(&item.base);
            let (status, ink) = if item.data.is_none() {
                ("Skipped", c.dim)
            } else if item.existing.is_some() {
                ("Replace", c.warning)
            } else if item.issue.is_some() {
                ("Needs setup", c.warning)
            } else {
                ("New", c.accent)
            };
            let name = match &item.previous {
                Some(old) if old != &item.name => format!("{old} → {}", item.name),
                _ => item.name.clone(),
            };
            let old = item.id.as_ref().and_then(|id| catalog.entries.get(id));
            let detail = if let Some(e) = old {
                format!(
                    "{} → {}",
                    date(e.info.update_date.as_deref()),
                    date(item.date.as_deref())
                )
            } else {
                format!(
                    "{} · {}",
                    base.map_or("Missing base", |b| b.info.display_name.as_str()),
                    date(item.date.as_deref())
                )
            };
            list = list.child(
                line()
                    .id(("incoming-template", index))
                    .control(name.clone(), c)
                    .role(gpui::Role::CheckBox)
                    .aria_toggled(item.selected.into())
                    .when(item.data.is_none(), |d| d.unavailable())
                    .debug_selector(move || format!("incoming-template-{index}"))
                    .gap(px(12.))
                    .p(px(if w.viewport_size().width < px(500.) {
                        10.
                    } else {
                        14.
                    }))
                    .flex_shrink_0()
                    .when(index == 0, |d| d.rounded_t(px(INNER_RADIUS)))
                    .when(index + 1 == items.len(), |d| d.rounded_b(px(INNER_RADIUS)))
                    .when(index > 0, |d| d.border_t_1().border_color(c.border))
                    .when(item.selected, |d| d.bg(c.wash))
                    .when(item.data.is_some(), |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(c.hover))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Modal::Import(options)) = &mut v.library.templates.modal
                                {
                                    options[index].selected = !options[index].selected;
                                    cx.notify();
                                }
                            }))
                    })
                    .child(style::check(c, item.selected, false))
                    .when(w.viewport_size().width >= px(500.), |d| {
                        d.child(cards::symbol(
                            base.map(|e| e.kind).unwrap_or_default(),
                            c,
                            false,
                        ))
                    })
                    .child(
                        column()
                            .flex_1()
                            .gap(px(2.))
                            .child(title(name))
                            .when(item.data.is_some(), |d| d.child(note(detail, c)))
                            .when_some(item.id.as_ref(), |d, id| d.child(note(id.clone(), c)))
                            .when_some(item.issue.as_ref(), |d, msg| {
                                d.child(note(msg.clone(), c).text_color(c.warning))
                            }),
                    )
                    .child(
                        div()
                            .text_color(ink)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_shrink_0()
                            .child(status),
                    ),
            );
        }
        column()
            .gap(px(16.))
            .child(
                div().text_color(c.sub).child(
                    "Choose templates to import. Selecting a matching ID replaces your copy.",
                ),
            )
            .child(list)
    }

    pub(super) fn save_draft(&mut self, cx: &mut Context<Self>) {
        let ws = &self.library.templates;
        let Some(d) = ws.draft() else { return };
        if ws.work.is_some()
            || d.name.trim().is_empty()
            || d.error(ws.catalog.as_ref().unwrap()).is_some()
        {
            return;
        }
        let draft = d.clone();
        let store = self.packages.as_ref().unwrap().templates_state().clone();
        let env = self.env.clone();
        self.template_job(
            async move {
                draft
                    .save(env, store)
                    .await
                    .map_err(|e| anyhow::anyhow!("{e:?}"))
            },
            |v, id, cx| {
                v.reload_templates(Some(id), cx);
                v.push_toast(ToastKind::Success, "Template saved", cx);
            },
            cx,
        );
    }
}
