// SPDX-License-Identifier: MPL-2.0

use super::*;
use resources::ResourceDialog;

#[derive(Clone)]
pub(super) enum Confirmation {
    Reset,
    Cache,
    Report(String),
    Remove(String, String),
}

impl ProjectsView {
    pub(super) fn confirm_setting(
        &mut self,
        action: Confirmation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.preferences;
        ws.confirm = Some(action);
        ws.focus
            .get_or_insert_with(|| cx.focus_handle())
            .focus(w, cx);
        cx.notify();
    }

    pub(super) fn choose_cli(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        };
        cx.spawn(async move |view, cx| {
            let result = prompt_and_parse(cx, options, keep_paths).await;
            let _ = view.update(cx, |v, cx| {
                if v.settings_form().is_none() {
                    return;
                }
                match result {
                    PickerOutcome::Cancelled => (),
                    PickerOutcome::Failed(e) => v.push_toast(ToastKind::Error, e.to_string(), cx),
                    PickerOutcome::Selected(mut paths) if paths.len() == 1 => {
                        let path = paths.pop().unwrap();
                        if let Some(path) = path
                            .to_str()
                            .filter(|_| path.is_file() && path.is_absolute())
                        {
                            v.save_cli(Some(path.to_owned()), cx);
                        } else {
                            v.push_toast(
                                ToastKind::Error,
                                v.language.ui("settings.choose_a_unity_cli_executable"),
                                cx,
                            );
                        }
                    }
                    _ => v.push_toast(
                        ToastKind::Error,
                        v.language.ui("settings.choose_a_unity_cli_executable"),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    pub(super) fn save_cli(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let config = self.env.config.clone();
        self.settings_job(
            async move {
                let mut guard = config.load_mut().await?;
                guard.unity_cli_path = path;
                guard.save().await?;
                Ok(())
            },
            self.language.ui("settings.unity_cli_selection_saved"),
            cx,
        );
    }

    fn settings_job(
        &mut self,
        job: impl Future<Output = Result<(), RustError>> + Send + 'static,
        success: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.library.preferences.busy {
            return;
        }
        self.library.preferences.busy = true;
        let task = self.env.tokio.spawn(job);
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                v.library.preferences.busy = false;
                if let Some(settings) = v.settings_form_mut() {
                    settings.load();
                }
                match result {
                    Ok(Ok(())) => v.push_toast(ToastKind::Success, success, cx),
                    Ok(Err(e)) => v.push_thrown_error(e, cx),
                    Err(e) => v.push_toast(ToastKind::Error, e.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn copy_system_info(&mut self, details: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(details));
        self.push_toast(
            ToastKind::Success,
            self.language.ui("settings.system_information_copied"),
            cx,
        );
    }

    fn apply_confirmation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.library.preferences.confirm.take() else {
            return;
        };
        match action {
            Confirmation::Reset => {
                let screen = self.settings.as_mut().unwrap();
                screen.set_theme(ThemeMode::Dark.as_str().into());
                screen.set_gui_compact(false);
                screen.set_gui_animation(true);
                let covers = std::mem::take(&mut self.library.prefs.covers);
                self.library.prefs = ProjectLibrary {
                    covers,
                    ..Default::default()
                };
                self.library.reset_scroll();
                self.store_preferences(cx);
                self.push_toast(
                    ToastKind::Success,
                    self.language.ui("settings.appearance_reset"),
                    cx,
                );
            }
            Confirmation::Report(details) => self.copy_system_info(details, cx),
            Confirmation::Cache => self.settings.as_mut().unwrap().clear_package_cache(),
            Confirmation::Remove(path, version) => {
                let io = self.env.io.clone();
                let installations = self.env.unity_hub_update.clone();
                self.settings_job(
                    async move {
                        alcom_core::operations::settings::remove_manual_unity(&io, &path, &version)
                            .await?;
                        installations.notify_installations_changed();
                        Ok(())
                    },
                    self.language.ui("settings.editor_removed_from_the_list"),
                    cx,
                );
            }
        }
        self.dismiss_preferences(w, cx);
    }

    pub(in crate::projects_view::library) fn dismiss_preferences(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(screen) = self.settings_form_mut() else {
            return;
        };
        if screen.saving_dialog() {
            return;
        }
        screen.close_dialog();
        screen.dialog_field_fhs.clear();
        self.library.preferences.confirm = None;
        self.library.preferences.focus = None;
        self.library.query_selected = false;
        w.blur(cx);
        cx.notify();
    }

    pub(super) fn edit_launch_settings(
        &mut self,
        env: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let screen = self.settings.as_mut().unwrap();
        if env {
            screen.open_environment_variables_dialog();
        } else {
            screen.open_launch_arguments_dialog();
        }
        self.library.argument_scroll.set_offset(Default::default());
        self.library.query_selected = false;
        self.library
            .preferences
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .focus(w, cx);
        cx.notify();
    }

    pub(in crate::projects_view) fn settings_overlay(
        &mut self,
        c: Palette,
        s: Size,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let screen = self
            .settings
            .as_mut()
            .or_else(|| self.setup.as_mut().map(|wizard| &mut wizard.settings))?;
        let ws = &mut self.library.preferences;
        if screen.dialog.is_none() && ws.confirm.is_none() {
            screen.dialog_field_fhs.clear();
            ws.focus = None;
            return self.preferences_menu(c, w, cx);
        }
        let focus = ws.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let mut modal = ResourceDialog {
            title: "",
            width: 490.,
            focus,
            body: column(),
            cancel: c.language.ui("common.cancel"),
            locked: false,
            buttons: vec![],
        };
        if let Some(action) = &ws.confirm {
            let (title, description, button, tone) = match action {
                Confirmation::Reset => (
                    c.language.ui("settings.reset_appearance"),
                    c.language.ui("settings.reset_hint").into(),
                    c.language.ui("common.reset_appearance"),
                    Tone::Primary,
                ),
                Confirmation::Cache => (
                    c.language.ui("settings.clear_package_cache"),
                    c.language.ui("settings.cache_hint").into(),
                    c.language.ui("common.clear_cache"),
                    Tone::Danger,
                ),
                Confirmation::Remove(_, version) => (
                    c.language.ui("settings.remove_unity_editor"),
                    c.language.message(
                        "settings.remove_editor_confirm",
                        crate::i18n::Values::new().var("version", (version).to_string()),
                    ),
                    c.language.ui("settings.remove_editor"),
                    Tone::Danger,
                ),
                Confirmation::Report(_) => (
                    c.language.ui("common.report_an_issue"),
                    c.language.ui("settings.report_hint").into(),
                    c.language.ui("settings.copy_details"),
                    Tone::Primary,
                ),
            };
            modal.title = title;
            modal.body = column()
                .gap(px(12.))
                .text_color(c.sub)
                .line_height(px(22.))
                .child(
                    div()
                        .id("confirmation-description")
                        .role(gpui::Role::Paragraph)
                        .aria_label(description.clone())
                        .child(description),
                );
            if let Confirmation::Report(details) = action {
                modal.body = modal.body.child(
                    div()
                        .bg(c.field)
                        .rounded(px(8.))
                        .p(px(12.))
                        .font_family(crate::i18n::RichStyle::default().mono_family)
                        .text_size(px(13.))
                        .text_color(c.text)
                        .child(details.clone()),
                );
            }
            modal.buttons.push(
                c.button("confirm-setting", button, None, tone, s.control)
                    .debug_selector(|| "confirm-setting".into())
                    .on_click(cx.listener(|v, _, w, cx| v.apply_confirmation(w, cx))),
            );
        } else if let Some(dialog) = &screen.dialog {
            let form = arguments::Form::Settings(dialog);
            let env = matches!(dialog, SettingsDialog::EnvironmentVariables(_));
            let count = form.field_count();
            let error = form.error_key();
            screen
                .dialog_field_fhs
                .resize_with(count, || cx.focus_handle());
            let saving = screen.saving_dialog();
            modal.title = if env {
                c.language.ui("common.environment_variables")
            } else {
                c.language.ui("settings.default_launch_arguments")
            };
            modal.width = 620.;
            modal.locked = saving;
            modal.body = self.launch_form(
                arguments::Form::Settings(self.settings.as_ref()?.dialog.as_ref()?),
                c,
                s,
                w,
                cx,
            );
            modal.buttons.push(
                c.button(
                    "save-launch-settings",
                    c.language.ui("common.save"),
                    None,
                    Tone::Primary,
                    s.control,
                )
                .debug_selector(|| "save-launch-settings".into())
                .when(error.is_some(), |b| b.opacity(0.45).unavailable(c.language))
                .when(error.is_none(), |b| {
                    b.on_click(cx.listener(move |v, _, _, cx| {
                        let screen = v.settings.as_mut().unwrap();
                        if env {
                            screen.save_environment_variables();
                        } else {
                            screen.save_launch_arguments();
                            v.library.invalidate_details();
                        }
                        cx.notify();
                    }))
                }),
            );
        }
        self.resource_dialog(modal, c, s, w, cx)
    }
}
