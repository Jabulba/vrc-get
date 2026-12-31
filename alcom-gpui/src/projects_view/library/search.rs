// SPDX-License-Identifier: MPL-2.0

//! Shared project and package search. GPUI supplies UTF-16 offsets when
//! replacing text, but plain typing can arrive without a range.

use super::*;
use style::{Tone, mark};

impl ProjectsView {
    pub(in crate::projects_view) fn workspace_search_range(
        &self,
        window: &Window,
    ) -> Option<Range<usize>> {
        let query: &str = match self.input_target(window) {
            InputTarget::SettingsSearch => &self.library.preferences.query,
            InputTarget::LaunchOptionArg(_)
            | InputTarget::RenameName
            | InputTarget::CopyName
            | InputTarget::SettingsLaunchArg(_)
            | InputTarget::SettingsEnvName(_)
            | InputTarget::SettingsEnvValue(_) => &self.focused_field_text(window),
            InputTarget::LogSearch => self.logs.as_ref()?.search(),
            InputTarget::TemplateField => &self.template_input_text(),
            InputTarget::Search if self.library_open() => &self.search_query,
            InputTarget::ManageSearch => &self.manage.as_ref()?.search,
            InputTarget::PackagesSearch if self.native_resource_open() => {
                self.packages.as_ref()?.search()
            }
            InputTarget::PackagesImportText
            | InputTarget::PackagesAddUrl
            | InputTarget::PackagesAddHeaderName(_)
            | InputTarget::PackagesAddHeaderValue(_)
                if self.native_repositories_open() =>
            {
                &self.focused_field_text(window)
            }
            _ => return None,
        };
        let end = query.encode_utf16().count();
        Some(if self.library.query_selected {
            0..end
        } else {
            end..end
        })
    }

    fn edit_search(&mut self, value: &str, window: &Window, cx: &mut Context<Self>) {
        match self.input_target(window) {
            InputTarget::LaunchOptionArg(i) => return self.set_launch_option_arg(i, value, cx),
            InputTarget::RenameName => return self.set_rename_name(value, cx),
            InputTarget::CopyName => return self.set_copy_name(value, cx),
            _ => (),
        }
        if self.library.templates.input.is_some() && self.template_modal_open() {
            self.write_template_input(value.to_string(), cx);
        } else if self.settings.is_some() {
            match self.input_target(window) {
                InputTarget::SettingsLaunchArg(i) => self.set_settings_launch_arg(i, value, cx),
                InputTarget::SettingsEnvName(i) => self.set_settings_env_name(i, value, cx),
                InputTarget::SettingsEnvValue(i) => self.set_settings_env_value(i, value, cx),
                _ => self.set_settings_search(value, cx),
            }
        } else if self.logs.is_some() {
            self.set_log_search(value, cx);
        } else if self.manage.is_some() {
            self.set_manage_search(value, cx);
        } else if self.native_resource_open() {
            self.set_packages_search(value, cx);
        } else {
            self.set_search_query(value, cx);
        }
    }

    pub(super) fn query_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let shortcut = key.modifiers.secondary(cx);
        let all = self.library.query_selected;
        let mut value = self.focused_field_text(window);
        match key.key.as_str() {
            "a" if shortcut => {
                self.library.query_selected = true;
                cx.notify();
            }
            "c" | "x" if shortcut && all => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
                if key.key == "x" {
                    self.edit_search("", window, cx);
                }
            }
            "v" if shortcut => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    if all {
                        value.clear();
                    }
                    value.push_str(text.lines().next().unwrap_or_default());
                    self.edit_search(&value, window, cx);
                }
            }
            "down"
                if self.manage.is_some() && self.dialog.is_none() && !key.modifiers.modified() =>
            {
                self.focus_package_result(0, window, cx);
            }
            "down" if self.library_open() && self.dialog.is_none() && !key.modifiers.modified() => {
                self.library.query_selected = false;
                self.focus_project(0, window, cx);
            }
            "escape" if value.is_empty() => window.blur(cx),
            "escape" => self.edit_search("", window, cx),
            "backspace" | "delete" if all => self.edit_search("", window, cx),
            "backspace" => {
                value.pop();
                self.edit_search(&value, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn workspace_search(
        &self,
        search: FocusHandle,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (id, clear, query, max_width): (_, _, &str, _) = if self.settings.is_some() {
            (
                "settings-search",
                "clear-settings-search",
                &self.library.preferences.query,
                if s.inner <= 530. { s.inner } else { 280. },
            )
        } else if let Some(logs) = &self.logs {
            (
                "log-search",
                "clear-log-search",
                logs.search(),
                if s.inner <= 660. { s.inner } else { 500. },
            )
        } else if self.native_users_open() || self.native_templates_open() {
            (
                "local-search",
                "clear-local-query",
                self.packages.as_ref().unwrap().search(),
                if s.inner <= 790. { s.inner } else { 400. },
            )
        } else if self.native_repositories_open() {
            (
                "repository-search",
                "clear-source-query",
                self.packages.as_ref().unwrap().search(),
                if s.inner < 585. { s.inner } else { 400. },
            )
        } else if let Some(m) = &self.manage {
            (
                "alcom-manage-search",
                "clear-package-search",
                &m.search,
                if s.inner < 625. { 620. } else { 365. },
            )
        } else {
            (
                "alcom-projects-search",
                "clear-project-query",
                &self.search_query,
                385.,
            )
        };
        let focused = search.is_focused(window);
        let placeholder: SharedString = if self.settings.is_some() {
            c.language.ui("library.search_settings").into()
        } else if self.logs.is_some() {
            c.language.ui("library.search_logs").into()
        } else if self.native_templates_open() {
            c.language.ui("library.search_templates").into()
        } else if self.native_users_open() {
            c.language.ui("library.search_user_packages").into()
        } else if self.native_repositories_open() {
            c.language.ui("library.search_repositories").into()
        } else if self.manage.is_some() {
            c.language.ui("library.search_packages").into()
        } else if self.language == Language::En {
            c.language.ui("library.search_projects").into()
        } else {
            self.tr("search:placeholder")
        };
        let mut field = div()
            .id(id)
            .debug_selector(move || id.into())
            .track_focus(&search.clone().tab_stop(true))
            .role(gpui::Role::SearchInput)
            .aria_label(placeholder.clone())
            .aria_value(query.to_owned())
            .aria_keyshortcuts(if cfg!(target_os = "macos") {
                "Meta+F"
            } else {
                "Control+F"
            })
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(13.))
            .min_w_0()
            .flex_1()
            .max_w(px(max_width))
            .h(px(s.control))
            .bg(c.field)
            .border_1()
            .border_color(if focused { c.accent } else { c.border })
            .rounded(px(9.))
            .text_color(c.sub)
            .cursor_text()
            .on_key_down(cx.listener(Self::query_key))
            .on_click(cx.listener(|this, _, window, cx| {
                this.library.query_selected = false;
                this.focus_search(window, cx);
                cx.notify();
            }))
            .child(mark(Icon::Search, 18., c.sub));
        let text = div().flex_1().min_w_0().truncate();
        if query.is_empty() {
            field = field.child(text.text_color(c.dim).child(placeholder)).when(
                s.inner >= 1000.
                    || (self.logs.is_some() && s.inner > 740.)
                    || (self.settings.is_some() && s.inner > 650.),
                |d| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(c.border)
                            .px(px(5.))
                            .child(if cfg!(target_os = "macos") {
                                "⌘ F"
                            } else {
                                "Ctrl F"
                            }),
                    )
                },
            );
        } else {
            field = field
                .child(
                    text.text_color(c.text)
                        .when(focused && self.library.query_selected, |d| d.bg(c.tint))
                        .child(query.to_owned()),
                )
                .child(
                    c.button(clear, "", Some(Icon::X), Tone::Bare, 24.)
                        .aria_label(c.language.ui("settings.clear_search"))
                        .on_click(cx.listener(|this, _, w, cx| this.edit_search("", w, cx))),
                );
        }
        FocusedFieldElement::new(search, cx.entity().clone(), field)
    }
}
