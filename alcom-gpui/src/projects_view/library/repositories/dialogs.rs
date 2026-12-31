// SPDX-License-Identifier: MPL-2.0

//! Add, import, export and removal confirmation. Downloads are separate
//! from the final write so users can inspect the source before adding it.

use super::*;
use crate::packages::{
    ImportDialog, header_fh_index,
    repositories::HeaderRow,
    sources::{descriptor, masked_input},
};
use alcom_core::operations::packages::{
    TauriDownloadRepository as Download, TauriRepositoryDescriptor,
};
use style::check;

#[derive(Clone, Copy)]
enum Submit {
    Review,
    Add,
    Edit,
    ReviewList,
    Import,
    Copy,
    Remove,
}

struct Dialog {
    title: &'static str,
    body: Div,
    wide: bool,
    action: Option<(Submit, String, bool)>,
    locked: bool,
}

impl Dialog {
    fn new(title: &'static str, body: Div) -> Self {
        Self {
            title,
            body,
            wide: false,
            action: None,
            locked: false,
        }
    }
    fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
    fn action(mut self, submit: Submit, label: impl Into<String>, enabled: bool) -> Self {
        self.action = Some((submit, label.into(), enabled));
        self
    }
    fn progress(lang: Language, label: String, locked: bool) -> Self {
        let mut dialog = Self::new(lang.ui("common.repositories"), div().child(label));
        dialog.locked = locked;
        dialog
    }
}

fn note(c: Palette, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.5))
        .line_height(px(19.))
        .text_color(c.sub)
        .child(text.into())
}

fn review_error(c: Palette, message: String) -> Stateful<Div> {
    note(c, message.clone())
        .text_color(c.warning)
        .id("source-review-error")
        .role(gpui::Role::Alert)
        .aria_label(message)
        .debug_selector(|| "source-review-error".into())
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn identity(name: &str, id: &str, url: &str, c: Palette) -> Div {
    line()
        .flex_1()
        .gap(px(12.))
        .child(source_icon(id, name, c, 42.))
        .child(
            column()
                .flex_1()
                .child(
                    div()
                        .text_size(px(15.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_owned()),
                )
                .child(note(c, url.to_owned())),
        )
}

impl ProjectsView {
    fn submit_source(&mut self, action: Submit, window: &mut Window, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        let screen = self.packages.as_mut().unwrap();
        match action {
            Submit::Review => screen.review_repository(),
            Submit::Add => screen.confirm_add_from_info(),
            Submit::Edit => screen.edit_repository(),
            Submit::ReviewList => screen.review_list(),
            Submit::Import => screen.confirm_import_packages(),
            Submit::Remove => {
                screen.confirm_remove_repo();
                screen.clear_review();
            }
            Submit::Copy => {
                let value = screen.export_preview();
                self.dismiss_resource_dialog(window, cx);
                self.copy_source(
                    value,
                    self.language.ui("repositories.repository_list_copied"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(in crate::projects_view) fn source_dialog(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let screen = self.packages.as_mut()?;
        if screen.dialog().is_none() && !screen.sources.export {
            return None;
        }
        let focus = screen
            .sources
            .dialog_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        match screen.dialog() {
            Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                rows,
                headers_open,
                ..
            })) => {
                let count = if *headers_open { rows.len() * 2 } else { 0 };
                screen
                    .header_fhs
                    .resize_with(count, || cx.focus_handle().tab_stop(true));
                let f = screen
                    .url_fh
                    .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
                if screen.pending_url_focus {
                    f.focus(window, cx);
                    screen.pending_url_focus = false;
                }
            }
            Some(PackagesDialog::Import(ImportDialog::ConfirmingList { .. }))
                if !screen.reading_list() =>
            {
                if screen.sources.import_focus.is_none() {
                    let f = cx.focus_handle().tab_stop(true);
                    f.focus(window, cx);
                    screen.sources.import_focus = Some(f);
                }
            }
            _ => {
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            }
        }
        let screen = self.packages.as_ref()?;
        let export = screen.sources.export;
        let dialog = if export {
            self.export_dialog(c, cx)
        } else {
            match screen.dialog()? {
                PackagesDialog::AddRepository(add) => self.add_source_dialog(add, c, window, cx),
                PackagesDialog::Import(import) => self.import_dialog(import, c, window, cx),
                PackagesDialog::RemoveRepo(remove) => {
                    let url = screen
                        .groups()
                        .find(&remove.id)
                        .and_then(|r| r.url)
                        .unwrap_or(&remove.id);
                    let message = c.language.ui("repositories.remove_hint");
                    let body = column()
                        .gap(px(16.))
                        .child(identity(&remove.display_name, &remove.id, url, c))
                        .child(div().text_color(c.sub).child(message));
                    Dialog::new(c.language.ui("repositories.remove_repository"), body).action(
                        Submit::Remove,
                        c.language.ui("common.remove_repository"),
                        true,
                    )
                }
                _ => return None,
            }
        };
        let mut buttons = Vec::new();
        if export {
            buttons.push(
                c.button(
                    "save-repositories",
                    c.language.ui("repositories.save_file"),
                    None,
                    Tone::Solid,
                    s.control,
                )
                .when(!screen.repository_busy(), |b| {
                    b.on_click(cx.listener(|this, _, _, cx| {
                        this.packages.as_mut().unwrap().request_export();
                        cx.notify();
                    }))
                }),
            );
        }
        if let Some((action, label, enabled)) = dialog.action {
            buttons.push(
                c.button(
                    "submit-source",
                    label,
                    None,
                    if matches!(action, Submit::Remove) {
                        Tone::Danger
                    } else {
                        Tone::Primary
                    },
                    s.control,
                )
                .debug_selector(|| "submit-source".into())
                .when(!enabled, |d| d.opacity(0.45).unavailable(c.language))
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |this, _, window, cx| {
                        this.submit_source(action, window, cx)
                    }))
                }),
            );
        }
        self.resource_dialog(
            resources::ResourceDialog {
                title: dialog.title,
                body: dialog.body,
                focus,
                width: if dialog.wide { 550. } else { 465. },
                locked: dialog.locked,
                cancel: if export {
                    c.language.ui("common.close")
                } else {
                    c.language.ui("common.cancel")
                },
                buttons,
            },
            c,
            s,
            window,
            cx,
        )
    }

    fn add_source_dialog(
        &self,
        add: &AddRepositoryDialog,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Dialog {
        match add {
            AddRepositoryDialog::Entering {
                url,
                headers_open,
                rows,
            } => {
                let screen = self.packages.as_ref().unwrap();
                let validation = descriptor(c.language, url, rows);
                let input = self.source_field(
                    screen.url_fh.as_ref().unwrap(),
                    "https://",
                    masked_input(c.language, url),
                    c,
                    window,
                    cx,
                );
                let mut body = column()
                    .gap(px(16.))
                    .child(
                        column()
                            .gap(px(6.))
                            .child(
                                line()
                                    .justify_between()
                                    .child(caption(c.language.ui("repositories.repository_url")))
                                    .child(self.paste_button(false, c, cx)),
                            )
                            .child(input)
                            .child(note(
                                c,
                                screen.sources.origin.clone().unwrap_or_else(|| {
                                    c.language
                                        .ui("repositories.paste_repository_url_vcc_link_alcom")
                                        .into()
                                }),
                            )),
                    )
                    .child(self.header_fields(rows, *headers_open, c, window, cx))
                    .when_some(screen.sources.error.clone(), |body, error| {
                        body.child(review_error(c, error))
                    });
                if let Err(err) = &validation
                    && !url.is_empty()
                {
                    body = body.child(note(c, *err).text_color(c.warning));
                } else if validation
                    .as_ref()
                    .is_ok_and(|repo| !repo.headers.is_empty())
                {
                    body = body.child(note(c, c.language.ui("repositories.header_warning")));
                } else if screen.sources.error.is_none() {
                    body = body.child(note(c, c.language.ui("repositories.review_hint")));
                }
                Dialog::new(c.language.ui("common.add_repository"), body).action(
                    Submit::Review,
                    c.language.ui("common.review_packages"),
                    validation.is_ok(),
                )
            }
            AddRepositoryDialog::Downloading => Dialog::progress(
                c.language,
                c.language
                    .ui("repositories.downloading_package_list")
                    .into(),
                false,
            ),
            AddRepositoryDialog::Adding => Dialog::progress(
                c.language,
                c.language.ui("repositories.adding_repository").into(),
                true,
            ),
            AddRepositoryDialog::Duplicated {
                duplicated_name, ..
            } => Dialog::new(
                c.language.ui("packages.already_added"),
                div().child(c.language.message(
                    "repositories.duplicate",
                    crate::i18n::Values::new().var(
                        "name",
                        (duplicate_name(duplicated_name, c.language)).to_string(),
                    ),
                )),
            )
            .action(
                Submit::Edit,
                c.language.ui("repositories.edit_repository"),
                true,
            ),
            AddRepositoryDialog::Confirming { info, url, headers } => {
                let body = column()
                    .gap(px(15.))
                    .child(
                        line()
                            .child(identity(&info.display_name, &info.id, url, c))
                            .child(
                                c.button("edit-source", "", Some(Icon::Pencil), Tone::Bare, 35.)
                                    .aria_label(c.language.ui("repositories.edit_repository"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_source(Submit::Edit, window, cx)
                                    })),
                            ),
                    )
                    .child(note(c, {
                        let mut id = c.language.message(
                            "repositories.repository_id_value",
                            Values::new().var("id", info.id.clone()),
                        );
                        if !headers.is_empty() {
                            id.push_str(" · ");
                            id.push_str(c.language.ui("repositories.with_headers"));
                        }
                        id
                    }))
                    .child(
                        column()
                            .gap(px(8.))
                            .child(
                                line()
                                    .gap(px(7.))
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(c.language.ui("common.packages"))
                                    .child(
                                        caption(info.packages.len().to_string())
                                            .bg(c.soft)
                                            .text_color(c.sub)
                                            .px(px(7.))
                                            .rounded(px(6.)),
                                    ),
                            )
                            .child(package_list(
                                info.packages.len(),
                                c,
                                PackageLayout::Review,
                                cx,
                            )),
                    );
                Dialog::new(c.language.ui("repositories.review_repository"), body)
                    .wide()
                    .action(Submit::Add, c.language.ui("common.add_repository"), true)
            }
        }
    }
    fn paste_button(&self, list: bool, c: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        line()
            .id("paste-source")
            .control(c.language.ui("common.paste"), c)
            .text_size(px(13.))
            .text_color(c.accent)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .child(c.language.ui("common.paste"))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    if list {
                        this.packages.as_mut().unwrap().enter_list(value);
                    } else {
                        this.set_packages_add_url(value.trim(), cx);
                        this.packages
                            .as_mut()
                            .unwrap()
                            .url_fh
                            .as_ref()
                            .unwrap()
                            .focus(window, cx);
                    }
                    this.library.query_selected = false;
                    cx.notify();
                }
            }))
    }

    fn header_fields(
        &self,
        rows: &[HeaderRow],
        open: bool,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = self.packages.as_ref().unwrap();
        let fields = &screen.header_fhs;
        let mut headers = column()
            .p(px(12.))
            .bg(c.field)
            .rounded(px(9.))
            .border_1()
            .border_color(c.border)
            .gap(px(8.))
            .child(
                line()
                    .id("toggle-source-headers")
                    .control(c.language.ui("repositories.request_headers"), c)
                    .aria_expanded(open)
                    .debug_selector(|| "headers-toggle".into())
                    .cursor_pointer()
                    .gap(px(6.))
                    .child(mark(
                        if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        14.,
                        c.text,
                    ))
                    .child(caption(c.language.ui("repositories.request_headers")))
                    .child(note(
                        c,
                        if rows.iter().any(|r| !r.name.is_empty()) {
                            c.language.ui("repositories.included")
                        } else {
                            c.language.ui("common.optional")
                        },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let screen = this.packages.as_mut().unwrap();
                        if let Some(PackagesDialog::AddRepository(
                            AddRepositoryDialog::Entering { headers_open, .. },
                        )) = screen.dialog_mut()
                        {
                            *headers_open = !open;
                        }
                        this.library.query_selected = false;
                        cx.notify();
                    })),
            );
        if !open {
            return headers;
        }
        for (i, row) in rows.iter().enumerate() {
            let name = self.source_field(
                &fields[header_fh_index(i, false)],
                c.language.ui("repositories.header_name"),
                row.name.clone(),
                c,
                window,
                cx,
            );
            let value = self.source_field(
                &fields[header_fh_index(i, true)],
                c.language.ui("common.value"),
                "•".repeat(row.value.chars().count().min(32)),
                c,
                window,
                cx,
            );
            let remove =
                c.button(("remove-header", i), "", Some(Icon::X), Tone::Bare, 31.)
                    .aria_label(c.language.message(
                        "repositories.remove_header",
                        crate::i18n::Values::new().var("number", (i + 1).to_string()),
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let screen = this.packages.as_mut().unwrap();
                        if let Some(PackagesDialog::AddRepository(
                            AddRepositoryDialog::Entering { rows, .. },
                        )) = screen.dialog_mut()
                        {
                            rows.remove(i);
                            if rows.is_empty() {
                                rows.push(HeaderRow::default());
                            }
                        }
                        screen.sources.error = None;
                        screen.url_fh.as_ref().unwrap().focus(window, cx);
                        this.library.query_selected = false;
                        cx.notify();
                    }));
            let pair = if window.viewport_size().width < px(360.) {
                column()
                    .gap(px(7.))
                    .child(line().gap(px(7.)).child(name).child(remove))
                    .child(line().child(value))
            } else {
                line().gap(px(7.)).child(name).child(value).child(remove)
            };
            headers = headers.child(pair);
        }
        headers.child(
            line().child(
                c.button(
                    "add-header",
                    c.language.ui("repositories.add_header"),
                    Some(Icon::Plus),
                    Tone::Bare,
                    25.,
                )
                .px(px(6.))
                .text_size(px(12.5))
                .on_click(cx.listener(|this, _, window, cx| {
                    let screen = this.packages.as_mut().unwrap();
                    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                        rows,
                        ..
                    })) = screen.dialog_mut()
                    {
                        rows.push(HeaderRow::default());
                    }
                    let f = cx.focus_handle().tab_stop(true);
                    f.focus(window, cx);
                    screen.header_fhs.push(f);
                    this.library.query_selected = false;
                    cx.notify();
                })),
            ),
        )
    }

    fn source_field(
        &self,
        focus: &FocusHandle,
        placeholder: &'static str,
        value: String,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let screen = self.packages.as_ref().unwrap();
        let list = screen.sources.import_focus.as_ref() == Some(focus);
        let header = screen.header_fhs.contains(focus);
        let active = focus.is_focused(window);
        let select = active && self.library.query_selected;
        let fh = focus.clone();
        let mut field = div()
            .id((
                "source-field",
                screen
                    .header_fhs
                    .iter()
                    .position(|f| f == focus)
                    .map(|i| i + 1)
                    .unwrap_or(0),
            ))
            .reveal_on_tab()
            .track_focus(focus)
            .role(if list {
                gpui::Role::MultilineTextInput
            } else {
                gpui::Role::TextInput
            })
            .aria_label(if list {
                c.language.ui("repositories.repository_list")
            } else if header {
                placeholder
            } else {
                c.language.ui("repositories.repository_url")
            })
            // The visible value has already masked request header credentials.
            .aria_value(value.clone())
            .min_w_0()
            .rounded(px(9.))
            .cursor_text()
            .border_1()
            .border_color(if active { c.accent } else { c.border })
            .bg(if header { c.card } else { c.field })
            .text_size(px(if header { 13. } else { 14. }))
            .line_height(px(21.))
            .px(px(if header { 9. } else { 12. }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.library.query_selected = false;
                fh.focus(window, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::source_input_key));
        let empty = value.is_empty();
        let caret = active && !select && !empty;
        let text = div()
            .min_w_0()
            .when(header, |d| d.truncate())
            .when(select, |d| d.bg(c.tint))
            .text_color(if empty { c.dim } else { c.text });
        let text = if caret && !list && !header {
            // Include the caret in the text layout so it follows a wrapped URL.
            let style = gpui::HighlightStyle {
                color: Some(c.accent.into()),
                ..Default::default()
            };
            let end = value.len();
            let line = format!("{value}│");
            let cursor = end..line.len();
            text.child(gpui::StyledText::new(line).with_highlights([(cursor, style)]))
        } else {
            text.child(if empty { placeholder.to_owned() } else { value })
        };
        if list {
            field = field
                .h(px(144.))
                .py(px(10.))
                .overflow_y_scroll()
                .child(text);
        } else {
            field = field
                .flex()
                .items_center()
                .when(header, |d| d.flex_1().h(px(38.)))
                // Keep the full destination visible before sending any headers.
                .when(!header, |d| d.min_h(px(38.)).flex_shrink_0().py(px(7.)))
                .child(text)
                .when(header && caret, |d| {
                    d.child(div().w(px(1.)).flex_shrink_0().h(px(17.)).bg(c.accent))
                });
        }
        FocusedFieldElement::new(focus.clone(), cx.entity().clone(), field)
    }

    fn source_input_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let shortcut = key.modifiers.secondary(cx);
        let list = matches!(self.input_target(window), InputTarget::PackagesImportText);
        match key.key.as_str() {
            "tab" => {
                self.library.query_selected = false;
                return;
            }
            "a" if shortcut => {
                self.library.query_selected = true;
                cx.notify();
            }
            "v" if shortcut => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_text_in_range(None, &text, window, cx);
                }
            }
            "backspace" | "delete" if self.library.query_selected => {
                self.replace_text_in_range(None, "", window, cx)
            }
            "backspace" => {
                let text = self.focused_field_text(window);
                if let Some(ch) = text.chars().next_back() {
                    let end = text.encode_utf16().count();
                    self.replace_text_in_range(Some(end - ch.len_utf16()..end), "", window, cx);
                }
            }
            "enter" if list && !shortcut => self.replace_text_in_range(None, "\n", window, cx),
            "enter" => self.submit_source(
                if list {
                    Submit::ReviewList
                } else {
                    Submit::Review
                },
                window,
                cx,
            ),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn export_dialog(&self, c: Palette, cx: &mut Context<Self>) -> Dialog {
        let screen = self.packages.as_ref().unwrap();
        let value = screen.export_preview();
        let n = value.lines().count();
        let mut body = column()
            .gap(px(16.))
            .child(
                div()
                    .text_color(c.sub)
                    .child(c.language.quantity("repositories.export_summary", n)),
            )
            .child(
                column()
                    .gap(px(7.))
                    .child(caption("repositories.alcomrepositories"))
                    .child(
                        div()
                            .id("export-preview")
                            .overflow_y_scroll()
                            .h(px(144.))
                            .rounded(px(9.))
                            .bg(c.field)
                            .border_1()
                            .border_color(c.border)
                            .p(px(12.))
                            .child(value),
                    ),
            );
        if screen
            .sources
            .catalog
            .headers
            .values()
            .any(|names| !names.is_empty())
        {
            let yes = screen.sources.include_headers;
            let controls = line()
                .id("save-source-headers")
                .control(
                    c.language
                        .ui("repositories.include_request_header_values_saved_file"),
                    c,
                )
                .role(gpui::Role::CheckBox)
                .aria_toggled(yes.into())
                .cursor_pointer()
                .gap(px(9.))
                .child(check(c, yes, false))
                .child(caption(
                    c.language
                        .ui("repositories.include_request_header_values_saved_file"),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.packages.as_mut().unwrap().sources.include_headers = !yes;
                    cx.notify();
                }));
            let hint = if yes {
                note(c, c.language.ui("repositories.credentials_warning")).text_color(c.warning)
            } else {
                note(c, c.language.ui("repositories.redaction_hint"))
            };
            body = body.child(column().gap(px(7.)).child(controls).child(hint));
        }
        Dialog::new(c.language.ui("repositories.export_repositories"), body).action(
            Submit::Copy,
            c.language.ui("repositories.copy_list"),
            !screen.repository_busy(),
        )
    }

    fn import_dialog(
        &self,
        import: &ImportDialog,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let state = &self.packages.as_ref().unwrap().sources;
        match import {
            ImportDialog::ConfirmingList { .. }
                if self.packages.as_ref().unwrap().reading_list() =>
            {
                Dialog::progress(
                    c.language,
                    c.language
                        .ui("repositories.reading_repository_lists")
                        .into(),
                    false,
                )
            }
            ImportDialog::ConfirmingList { .. } => {
                let field = self.source_field(
                    state.import_focus.as_ref().unwrap(),
                    c.language
                        .ui("repositories.one_url_repository_link_per_line"),
                    masked_input(c.language, &state.list),
                    c,
                    window,
                    cx,
                );
                let body = column()
                    .gap(px(14.))
                    .child(
                        div().text_color(c.sub).child(
                            state.origin.clone().unwrap_or_else(|| {
                                c.language.ui("repositories.import_hint").into()
                            }),
                        ),
                    )
                    .child(
                        column()
                            .gap(px(7.))
                            .child(
                                line()
                                    .justify_between()
                                    .child(caption(c.language.ui("repositories.repository_list")))
                                    .child(self.paste_button(true, c, cx)),
                            )
                            .child(field),
                    )
                    .when_some(state.error.clone(), |d, error| {
                        d.child(review_error(c, error))
                    })
                    .child(
                        line().child(
                            c.button(
                                "pick-source-list",
                                c.language.ui("common.open_file"),
                                Some(Icon::FolderOpen),
                                Tone::Solid,
                                34.,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.packages.as_mut().unwrap().start_import();
                                cx.notify();
                            })),
                        ),
                    );
                Dialog::new(c.language.ui("repositories.import_repositories"), body).action(
                    Submit::ReviewList,
                    c.language.ui("repositories.review_list"),
                    !state.list.trim().is_empty(),
                )
            }
            ImportDialog::Downloading { downloaded, total } => Dialog::progress(
                c.language,
                c.language.message(
                    "repositories.checking",
                    crate::i18n::Values::new()
                        .var("downloaded", (downloaded).to_string())
                        .var("total", (total).to_string()),
                ),
                false,
            ),
            ImportDialog::Adding => Dialog::progress(
                c.language,
                c.language.ui("repositories.adding_repositories").into(),
                true,
            ),
            ImportDialog::ConfirmingPackages { pairs, open } => {
                self.import_review(pairs, *open, c, cx)
            }
        }
    }
    fn import_review(
        &self,
        pairs: &[(TauriRepositoryDescriptor, Download)],
        open: Option<usize>,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let state = &self.packages.as_ref().unwrap().sources;
        let mut skipped = state
            .invalid
            .iter()
            .map(|&line| {
                (
                    line,
                    c.language.message(
                        "repositories.invalid_line",
                        crate::i18n::Values::new().var("line", (line).to_string()),
                    ),
                )
            })
            .collect::<Vec<_>>();
        let mut ready = 0;
        let mut selected = 0;
        let mut sources = column();
        for (i, (source, result)) in pairs.iter().enumerate() {
            let info = match result {
                Download::Success { value } => value,
                _ => {
                    let line = state.lines.get(i).copied().unwrap_or(i + 1);
                    let host = source.url.host_str().unwrap_or_default();
                    let reason = match result {
                        Download::Duplicated {
                            duplicated_name, ..
                        } => c.language.message(
                            "repositories.duplicate",
                            crate::i18n::Values::new().var(
                                "name",
                                (duplicate_name(duplicated_name, c.language)).to_string(),
                            ),
                        ),
                        Download::BadUrl => {
                            c.language.ui("repositories.invalid_repository_url").into()
                        }
                        _ => c
                            .language
                            .ui("repositories.could_not_download_this_repository")
                            .into(),
                    };
                    skipped.push((
                        line,
                        c.language.message(
                            "repositories.line_error",
                            crate::i18n::Values::new()
                                .var("line", (line).to_string())
                                .var("host", (host).to_string())
                                .var("reason", (reason).to_string()),
                        ),
                    ));
                    continue;
                }
            };
            let expanded = open == Some(i);
            let yes = !state.excluded.contains(&i);
            selected += usize::from(yes);
            ready += 1;
            let checkbox = line()
                .id(("source-import-check", i))
                .control(
                    c.language.message(
                        "repositories.import_named",
                        crate::i18n::Values::new().var("name", (info.display_name).to_string()),
                    ),
                    c,
                )
                .role(gpui::Role::CheckBox)
                .aria_toggled(yes.into())
                .debug_selector(move || format!("source-import-check-{i}"))
                .h(px(22.))
                .cursor_pointer()
                .child(check(c, yes, false))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let excluded = &mut this.packages.as_mut().unwrap().sources.excluded;
                    if !excluded.remove(&i) {
                        excluded.insert(i);
                    }
                    cx.notify();
                }));
            let title = line()
                .id(("source-import-expand", i))
                .control(info.display_name.clone(), c)
                .aria_expanded(expanded)
                .flex_1()
                .cursor_pointer()
                .gap(px(5.))
                .child(mark(
                    if expanded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    14.,
                    c.sub,
                ))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(info.display_name.clone()),
                )
                .child(note(
                    c,
                    format!("· {}", package_count(info.packages.len(), c.language)),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                        open,
                        ..
                    })) = this.packages.as_mut().unwrap().dialog_mut()
                    {
                        *open = (!expanded).then_some(i);
                        cx.notify();
                    }
                }));
            let meta = if source.headers.is_empty() {
                source.url.to_string()
            } else {
                format!(
                    "{} · {}",
                    source.url,
                    c.language.ui("repositories.with_headers")
                )
            };
            sources = sources.child(
                column()
                    .border_t_1()
                    .border_color(c.border)
                    .py(px(12.))
                    .child(line().gap(px(12.)).child(checkbox).child(title))
                    .when(expanded, |d| {
                        d.child(div().ml(px(28.)).my(px(10.)).child(package_list(
                            info.packages.len(),
                            c,
                            PackageLayout::Review,
                            cx,
                        )))
                    })
                    .child(note(c, meta).ml(px(28.)).truncate()),
            );
        }
        skipped.sort_by_key(|(line, _)| *line);
        let summary = line()
            .justify_between()
            .child(caption(
                c.language.message(
                    "repositories.review_totals",
                    crate::i18n::Values::new()
                        .var("ready", (ready).to_string())
                        .var("skipped", (skipped.len()).to_string()),
                ),
            ))
            .child(
                c.button(
                    "edit-source-list",
                    c.language.ui("repositories.edit_list"),
                    Some(Icon::Pencil),
                    Tone::Bare,
                    35.,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let screen = this.packages.as_mut().unwrap();
                    let list = std::mem::take(&mut screen.sources.list);
                    screen.enter_list(list);
                    cx.notify();
                })),
            );
        let body =
            column()
                .gap(px(16.))
                .child(summary)
                .child(sources)
                .when(!skipped.is_empty(), |d| {
                    d.child(
                        column()
                            .p(px(14.))
                            .gap(px(4.))
                            .rounded(px(9.))
                            .bg(rgb(0xefbd79).opacity(0.08))
                            .child(caption(c.language.ui("repositories.skipped")).text_color(
                                if c.card.r < 0.5 {
                                    rgb(0xefbd79)
                                } else {
                                    rgb(0x875111)
                                },
                            ))
                            .children(
                                skipped
                                    .into_iter()
                                    .map(|(_, reason)| note(c, reason).text_color(c.text)),
                            ),
                    )
                });
        Dialog::new(c.language.ui("repositories.review_import"), body)
            .wide()
            .action(
                Submit::Import,
                c.language.quantity("repositories.add_count", selected),
                selected > 0,
            )
    }
}

fn duplicate_name(name: &str, lang: crate::i18n::Language) -> &str {
    match name {
        OFFICIAL_REPO_ID => lang.ui("packages.vrchat_official"),
        CURATED_REPO_ID => lang.ui("packages.vrchat_curated"),
        "" => lang.ui("repositories.this_repository"),
        _ => name,
    }
}
