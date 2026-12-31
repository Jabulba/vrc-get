// SPDX-License-Identifier: MPL-2.0

//! Shared by the project override and Settings. Each row is one argument,
//! even if it contains whitespace, quotes or a path.
use super::*;
use crate::settings::LaunchArgumentsDialog;
use resources::{column, line, switch};
use style::Tone;

pub(super) enum Form<'a> {
    Project(&'a dialogs::LaunchOptionsDialogState),
    Settings(&'a SettingsDialog),
}

impl Form<'_> {
    fn arguments(&self) -> Option<&LaunchArgumentsDialog> {
        match self {
            Self::Project(d) => Some(&d.dialog),
            Self::Settings(SettingsDialog::LaunchArguments(a)) => Some(a),
            Self::Settings(SettingsDialog::EnvironmentVariables(_)) => None,
        }
    }

    pub(super) fn field_count(&self) -> usize {
        match self {
            Self::Settings(SettingsDialog::EnvironmentVariables(e)) => e.entries.len() * 2,
            _ => self
                .arguments()
                .filter(|a| a.customize)
                .map_or(0, |a| a.args.len()),
        }
    }

    pub(super) fn error_key(&self) -> Option<&'static str> {
        match self {
            Self::Settings(SettingsDialog::EnvironmentVariables(e)) => e.error_key(),
            _ => self.arguments()?.error_key(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Up,
    Down,
    Insert,
    Remove,
    Custom,
    Reset,
}

impl Edit {
    fn apply(self, d: &mut LaunchArgumentsDialog, i: usize) -> usize {
        match self {
            Edit::Custom => {
                d.customize = !d.customize;
                if d.customize && d.args.is_empty() {
                    d.args.push(String::new());
                }
            }
            Edit::Up => d.move_up(i),
            Edit::Down => d.move_down(i),
            Edit::Insert => {
                d.customize = true;
                d.args.insert(i.min(d.args.len()), String::new());
            }
            Edit::Remove => d.remove(i),
            Edit::Reset => d.args = d.default_args.clone(),
        }
        if d.customize { d.args.len() } else { 0 }
    }
}

impl ProjectsView {
    fn edit_options(&mut self, i: usize, action: Edit, w: &mut Window, cx: &mut Context<Self>) {
        let (fields, focus, len, stride) =
            if let Some(ProjectDialog::LaunchOptions(state)) = &mut self.dialog {
                if state.saving.is_some() {
                    return;
                }
                let len = action.apply(&mut state.dialog, i);
                (
                    &mut self.launch_options_fhs,
                    &self.library.prompt_focus,
                    len,
                    1,
                )
            } else {
                let Some(screen) = self.settings.as_mut().filter(|s| !s.saving_dialog()) else {
                    return;
                };
                let (len, stride) = match &mut screen.dialog {
                    Some(SettingsDialog::LaunchArguments(d)) => (action.apply(d, i), 1),
                    Some(SettingsDialog::EnvironmentVariables(d)) => {
                        match action {
                            Edit::Custom | Edit::Reset => return,
                            Edit::Up => d.move_up(i),
                            Edit::Down => d.move_down(i),
                            Edit::Insert => d.entries.insert(i, Default::default()),
                            Edit::Remove => d.remove(i),
                        }
                        (d.entries.len(), 2)
                    }
                    None => return,
                };
                (
                    &mut screen.dialog_field_fhs,
                    &self.library.preferences.focus,
                    len,
                    stride,
                )
            };
        let to = match action {
            Edit::Up => i.saturating_sub(1),
            Edit::Down => i + 1,
            _ => i,
        }
        .min(len.saturating_sub(1));
        fields.resize_with(len * stride, || cx.focus_handle());
        self.library.argument_scroll.scroll_to_item(to);
        if let Some(fh) = fields.get(to * stride).or(focus.as_ref()) {
            fh.focus(w, cx);
        }
        self.library.query_selected = false;
        cx.notify();
    }

    fn option_focus(&self) -> &[FocusHandle] {
        if matches!(self.dialog, Some(ProjectDialog::LaunchOptions(_))) {
            &self.launch_options_fhs
        } else {
            self.settings.as_ref().map_or(&[], |s| &s.dialog_field_fhs)
        }
    }

    pub(super) fn launch_form(
        &self,
        form: Form<'_>,
        c: Palette,
        s: Size,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let fields = self.option_focus();
        let args = form.arguments();
        let env = args.is_none();
        let custom = args.is_some_and(|a| a.customize);
        let error = form.error_key();
        let project = matches!(form, Form::Project(_));
        let narrow = w.viewport_size().width < px(555.);
        let n = if env { fields.len() / 2 } else { fields.len() };
        let description = if project && !custom {
            c.language
                .ui("launch.using_default_launch_arguments_from_settings")
        } else if project {
            c.language.ui("launch.arguments_hint")
        } else if env {
            c.language.ui("launch.variables_hint")
        } else {
            c.language.ui("launch.defaults_hint")
        };
        let mut body = column()
            .gap(px(12.))
            .text_color(c.sub)
            .child(div().line_height(px(21.)).child(description));
        if !env {
            body = body.child(
                line()
                    .justify_between()
                    .text_color(c.text)
                    .child(if custom && n > 0 {
                        c.language.message(
                            "launch.custom_count",
                            crate::i18n::Values::new().var("count", (n).to_string()),
                        )
                    } else {
                        c.language.ui("launch.custom_arguments").to_owned()
                    })
                    .child(
                        switch(c, custom)
                            .id("custom-arguments")
                            .control(c.language.ui("launch.custom_arguments"), c)
                            .role(gpui::Role::Switch)
                            .aria_toggled(custom.into())
                            .debug_selector(|| "custom-arguments".into())
                            .cursor_pointer()
                            .on_click(
                                cx.listener(|v, _, w, cx| v.edit_options(0, Edit::Custom, w, cx)),
                            ),
                    ),
            );
        }
        if project && !custom {
            let defaults = &args.unwrap().default_args;
            if defaults.is_empty() {
                body = body.child(
                    div()
                        .text_size(px(13.))
                        .child(c.language.ui("launch.no_default_arguments_set")),
                );
            }
            for arg in defaults {
                body = body.child(
                    div()
                        .rounded(px(8.))
                        .bg(c.field)
                        .border_1()
                        .border_color(c.border)
                        .px(px(10.))
                        .py(px(9.))
                        .font_family(crate::i18n::RichStyle::default().mono_family)
                        .text_size(px(13.))
                        .child(arg.clone()),
                );
            }
            return body;
        }
        if n == 0 {
            body = body.child(div().text_size(px(13.)).child(if env {
                c.language.ui("launch.no_environment_variables_set")
            } else if custom {
                c.language.ui("launch.no_arguments_added")
            } else {
                c.language.ui("launch.unity_will_use_its_default_arguments")
            }));
        }
        let input = |index: usize, placeholder: &'static str, value: &str| {
            let focus = fields[index].clone();
            let active = focus.is_focused(w);
            let field = line()
                .id(("launch-field", index))
                .debug_selector(move || format!("launch-field-{index}"))
                .reveal_on_tab()
                .track_focus(&focus.clone().tab_stop(true))
                .role(gpui::Role::TextInput)
                .aria_label(format!(
                    "{placeholder} {}",
                    if env { index / 2 + 1 } else { index + 1 }
                ))
                .aria_value(value.to_owned())
                .flex_1()
                .px(px(10.))
                .h(px(38.))
                .border_1()
                .border_color(if active { c.accent } else { c.border })
                .rounded(px(8.))
                .bg(c.field)
                .text_color(if value.is_empty() { c.dim } else { c.text })
                .cursor_text()
                .text_size(px(13.))
                .font_family(crate::i18n::RichStyle::default().mono_family)
                .child(
                    div()
                        .truncate()
                        .when(active && self.library.query_selected, |d| d.bg(c.tint))
                        .child(if value.is_empty() {
                            placeholder.to_string()
                        } else {
                            value.to_owned()
                        }),
                )
                .when(
                    active && !value.is_empty() && !self.library.query_selected,
                    |d| d.child(div().w_px().h(px(16.)).bg(c.accent)),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.library.query_selected = false;
                    if let Some(fh) = v.option_focus().get(index) {
                        fh.focus(w, cx);
                    }
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, w, cx| {
                    match e.keystroke.key.as_str() {
                        "escape" => (),
                        "tab" => v.library.query_selected = false,
                        _ => v.query_key(e, w, cx),
                    }
                }));
            FocusedFieldElement::new(focus, cx.entity().clone(), field)
        };
        // Keep the controls and any validation feedback visible when the
        // argument list grows. Tab and row operations reveal the new focus.
        let max_height = (w.viewport_size().height - px(if project { 440. } else { 400. }))
            .max(px(if narrow { 164. } else { 94. }));
        let mut rows = column()
            .gap(px(12.))
            .id("launch-rows")
            .max_h(max_height)
            .overflow_y_scroll()
            .scroll_controls(&self.library.argument_scroll);
        for i in 0..n {
            let fields = match &form {
                Form::Settings(SettingsDialog::EnvironmentVariables(e)) => line()
                    .gap(px(8.))
                    .child(input(i * 2, c.language.ui("common.name"), &e.entries[i].0))
                    .child(input(
                        i * 2 + 1,
                        c.language.ui("common.value"),
                        &e.entries[i].1,
                    )),
                _ => line().child(input(
                    i,
                    c.language.ui("launch.argument"),
                    &args.unwrap().args[i],
                )),
            };
            let tools = line().gap(px(3.)).flex_shrink_0().justify_end().children(
                [
                    (Edit::Up, Icon::ArrowUp, i == 0),
                    (Edit::Down, Icon::ArrowDown, i + 1 == n),
                    (Edit::Insert, Icon::Plus, false),
                    (Edit::Remove, Icon::Trash2, false),
                ]
                .map(|(act, icon, disabled)| {
                    c.button(
                        SharedString::from(format!("option-{act:?}-{i}")),
                        "",
                        Some(icon),
                        if matches!(act, Edit::Remove) {
                            Tone::BareDanger
                        } else {
                            Tone::Bare
                        },
                        32.,
                    )
                    // Keep the fields consecutive. Row tools form a second pass
                    // in this dialog's tab group, including for reverse traversal.
                    .tab_index(1)
                    .aria_label(c.language.message(
                        match act {
                            Edit::Up => "launch.move_up",
                            Edit::Down => "launch.move_down",
                            Edit::Insert => "launch.insert_after",
                            Edit::Remove => "launch.remove_row",
                            _ => unreachable!(),
                        },
                        Values::new().var("number", (i + 1).to_string()),
                    ))
                    .debug_selector(move || format!("option-{act:?}-{i}"))
                    .when(disabled, |b| b.opacity(0.35).unavailable(c.language))
                    .when(!disabled, |b| {
                        b.on_click(cx.listener(move |v, _, w, cx| {
                            v.edit_options(
                                if matches!(act, Edit::Insert) {
                                    i + 1
                                } else {
                                    i
                                },
                                act,
                                w,
                                cx,
                            )
                        }))
                    })
                }),
            );
            rows = rows.child(
                if narrow {
                    column().gap(px(4.)).child(fields).child(tools)
                } else {
                    line().gap(px(8.)).child(fields.flex_1()).child(tools)
                }
                .flex_shrink_0(),
            );
        }
        if n > 0 {
            body = body.child(rows);
        }
        body = body.child(
            line()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    c.button(
                        "add-option",
                        if env {
                            c.language.ui("launch.add_variable")
                        } else {
                            c.language.ui("launch.add_argument")
                        },
                        Some(Icon::Plus),
                        Tone::Solid,
                        s.control,
                    )
                    .debug_selector(|| "add-option".into())
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.edit_options(n, Edit::Insert, w, cx)),
                    ),
                )
                .when(project, |row| {
                    row.child(
                        c.button(
                            "reset-options",
                            c.language.ui("common.reset"),
                            None,
                            Tone::Solid,
                            s.control,
                        )
                        .debug_selector(|| "reset-options".into())
                        .on_click(cx.listener(|v, _, w, cx| v.edit_options(0, Edit::Reset, w, cx))),
                    )
                }),
        );
        if let Some(key) = error {
            let label = match key {
                "settings:hint:duplicated environment variable names" => {
                    c.language.ui("launch.variable_names_must_be_unique").into()
                }
                "projects:hint:some arguments are empty" => c
                    .language
                    .ui("launch.enter_valid_argument_remove_empty_row")
                    .into(),
                _ => self.tr(key),
            };
            body = body.child(div().text_color(c.danger).text_size(px(13.)).child(label));
        }
        body
    }
}
