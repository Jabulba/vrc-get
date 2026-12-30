// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::projects_view::library) enum Field {
    Name,
    Unity,
    Range(String),
    Search,
    Project,
    Location,
}
#[derive(Clone)]
pub(super) enum Action {
    Edit(String, bool),
    Export(String),
    Remove(String),
    Open(String),
    Base(String),
    Range(Option<String>, Option<String>),
    Template(String),
    Unity(String),
    Location(String),
}
pub(super) struct Selection {
    pub label: String,
    pub action: Action,
    pub icon: Option<Icon>,
    pub disabled: bool,
}
impl Selection {
    pub fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action,
            icon: None,
            disabled: false,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}
pub(in crate::projects_view) struct Menu {
    pub position: Point<Pixels>,
    pub focus: FocusHandle,
    choices: std::rc::Rc<Vec<Selection>>,
    pub active: Option<usize>,
    pub actions: bool,
    scroll: ScrollHandle,
}

impl ProjectsView {
    pub(in crate::projects_view) fn template_input_focused(&self, w: &Window) -> bool {
        let ws = &self.library.templates;
        ws.input.is_some()
            && ws.input_focus.as_ref().is_some_and(|f| f.is_focused(w))
            && self.template_modal_open()
    }
    fn field_value(&self, field: &Field) -> String {
        if let Some(d) = self.library.templates.draft() {
            match field {
                Field::Name => d.name.clone(),
                Field::Search => d.query.clone(),
                Field::Unity => d.unity.clone(),
                Field::Range(id) => d.packages.get(id).cloned().unwrap_or_default(),
                _ => String::new(),
            }
        } else if let Some(ProjectDialog::Create(state)) = &self.dialog {
            match field {
                Field::Project => state.name_raw.clone(),
                Field::Location => state.location.to_string_lossy().to_string(),
                _ => String::new(),
            }
        } else {
            String::new()
        }
    }
    pub(in crate::projects_view) fn template_input_text(&self) -> String {
        self.library
            .templates
            .input
            .as_ref()
            .map(|f| self.field_value(f))
            .unwrap_or_default()
    }
    pub(in crate::projects_view) fn write_template_input(
        &mut self,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.library.templates.input.clone() else {
            return;
        };
        self.library.query_selected = false;
        let text = text.lines().next().unwrap_or_default().to_owned();
        if let Some(d) = self.library.templates.draft_mut() {
            match field {
                Field::Name => d.name = text,
                Field::Unity => d.unity = text,
                Field::Search => d.query = text,
                Field::Range(id) => {
                    if let Some(range) = d.packages.get_mut(&id) {
                        *range = text;
                    }
                }
                _ => return,
            }
        } else if let Some(ProjectDialog::Create(state)) = &mut self.dialog {
            if !matches!(state.phase, CreatePhase::Entering) {
                return;
            }
            match field {
                Field::Project => self.set_create_name(&text, cx),
                Field::Location => {
                    state.location = text.into();
                    self.schedule_create_check(cx);
                }
                _ => return,
            }
        }
        cx.notify();
    }
    pub(super) fn template_field(
        &self,
        field: Field,
        placeholder: &'static str,
        c: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let ws = &self.library.templates;
        let value = self.field_value(&field);
        let focus = ws.input_focus.as_ref().unwrap().clone();
        let current = ws.input.as_ref() == Some(&field);
        let active = current && focus.is_focused(w);
        let selected = active && self.library.query_selected;
        let small = matches!(field, Field::Range(_));
        let empty = value.is_empty();
        let element = line()
            .id(SharedString::from(format!("template-field-{field:?}")))
            .w_full()
            .flex_shrink_0()
            .h(px(if small { 32. } else { 38. }))
            .rounded(px(if small { 7. } else { 9. }))
            .border_1()
            .border_color(if active { c.accent } else { c.border })
            .bg(c.field)
            .px(px(if small { 8. } else { 12. }))
            .cursor_text()
            .text_size(px(if small { 12.5 } else { 14. }))
            .when(current, |d| d.track_focus(&focus))
            .child(
                div()
                    .truncate()
                    .text_color(if empty { c.dim } else { c.text })
                    .when(selected, |d| d.bg(c.tint))
                    .child(if empty { placeholder.into() } else { value }),
            )
            .when(active && !empty && !selected, |d| {
                d.child(div().w(px(1.)).h(px(17.)).flex_shrink_0().bg(c.accent))
            })
            .when(field == Field::Search && !empty, |d| {
                d.child(
                    c.button("clear-template-options", "", Some(Icon::X), Tone::Bare, 25.)
                        .ml_auto()
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(d) = v.library.templates.draft_mut() {
                                d.query.clear();
                            }
                            v.library.templates.focus_input(Field::Search);
                            v.library.query_selected = false;
                            cx.notify();
                        })),
                )
            })
            .on_click(cx.listener(move |v, _, _, cx| {
                v.library.query_selected = false;
                v.library.templates.focus_input(field.clone());
                cx.notify();
            }))
            .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => return,
                    "enter" if v.library.templates.input == Some(Field::Search) => {
                        let id = v.package_options().first().map(|(id, _)| id.to_string());
                        if let Some(id) = id {
                            v.add_requirement(id, cx);
                        }
                    }
                    "enter" if matches!(v.dialog, Some(ProjectDialog::Create(_))) => {
                        v.submit_new_project(cx)
                    }
                    "tab" => v.next_template_input(e.keystroke.modifiers.shift, cx),
                    _ => {
                        v.query_key(e, w, cx);
                        return;
                    }
                }
                cx.stop_propagation();
            }));
        if current {
            FocusedFieldElement::new(focus, cx.entity().clone(), element).into_any_element()
        } else {
            element.into_any_element()
        }
    }
    fn next_template_input(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let mut fields = Vec::new();
        let ws = &mut self.library.templates;
        if let Some(d) = ws.draft() {
            fields.push(Field::Name);
            if d.custom_unity {
                fields.push(Field::Unity);
            }
            if d.picking {
                fields.push(Field::Search);
            } else {
                fields.extend(
                    d.packages
                        .keys()
                        .filter(|id| d.custom.contains(*id))
                        .cloned()
                        .map(Field::Range),
                );
            }
        } else {
            fields.extend([Field::Project, Field::Location]);
        }
        let pos = fields
            .iter()
            .position(|f| Some(f) == ws.input.as_ref())
            .unwrap_or(0);
        ws.focus_input(
            fields[(pos + if reverse { fields.len() - 1 } else { 1 }) % fields.len()].clone(),
        );
        self.library.query_selected = true;
        cx.notify();
    }

    pub(super) fn select_control(
        &self,
        key: impl Into<SharedString>,
        label: String,
        choices: Vec<Selection>,
        small: bool,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enabled = !choices.is_empty();
        let ink = if enabled { c.text } else { c.sub };
        let mut control = line()
            .id(key.into())
            .h(px(if small { 32. } else { 38. }))
            .w_full()
            .flex_shrink_0()
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(c.border)
            .bg(c.field)
            .px(px(if small { 8. } else { 12. }))
            .text_color(ink)
            .text_size(px(if small { 12.5 } else { 14. }))
            .child(div().flex_1().truncate().child(label))
            .child(mark(Icon::ChevronDown, 15., ink));
        if enabled {
            let choices = std::rc::Rc::new(choices);
            control = control
                .cursor_pointer()
                .hover(move |d| d.border_color(c.dim))
                .on_click(cx.listener(move |v, e: &gpui::ClickEvent, w, cx| {
                    v.open_template_menu(choices.clone(), e.position(), false, w, cx);
                }));
        }
        control
    }

    pub(super) fn row_menu(
        &mut self,
        id: &str,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.packages.as_ref().is_none_or(|s| s.template_busy()) {
            return;
        }
        let Some(entry) = self
            .library
            .templates
            .catalog
            .as_ref()
            .and_then(|c| c.entries.get(id))
        else {
            return;
        };
        let actions = if entry.category() == Category::Vcc {
            vec![
                Selection::new(
                    "Open folder",
                    Action::Open(entry.info.source_path.clone().unwrap_or_default()),
                )
                .icon(Icon::FolderOpen),
            ]
        } else {
            vec![
                Selection::new("Edit template", Action::Edit(id.into(), false)).icon(Icon::Pencil),
                Selection::new("Duplicate", Action::Edit(id.into(), true)).icon(Icon::Copy),
                Selection::new("Export template", Action::Export(id.into()))
                    .icon(Icon::FileUp)
                    .disabled(entry.info.has_unitypackage),
                Selection::new("Remove template", Action::Remove(id.into())).icon(Icon::Trash2),
            ]
        };
        self.open_template_menu(std::rc::Rc::new(actions), point, true, w, cx);
    }

    pub(super) fn open_template_menu(
        &mut self,
        choices: std::rc::Rc<Vec<Selection>>,
        position: Point<Pixels>,
        actions: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.library.templates.menu = Some(Menu {
            choices,
            position,
            focus,
            actions,
            active: None,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    fn menu_action(&mut self, index: usize, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        let Some(item) = ws
            .menu
            .as_ref()
            .and_then(|m| m.choices.get(index))
            .filter(|o| !o.disabled)
        else {
            return;
        };
        let action = item.action.clone();
        ws.menu = None;
        self.library.query_selected = false;
        match action {
            Action::Open(path) => self
                .packages
                .as_mut()
                .unwrap()
                .open_template_directory(Some(&path)),
            Action::Edit(id, duplicate) => self.edit_template(Some(&id), duplicate, cx),
            Action::Remove(id) => ws.modal = Some(Modal::Remove(id)),
            Action::Export(id) => self.export_template(&id, cx),
            Action::Base(base) => {
                if let (Some(Modal::Editor(d)), Some(catalog)) = (&mut ws.modal, &ws.catalog)
                    && d.base != base
                {
                    d.base = base;
                    d.inherited = false;
                    if d.versions(catalog).is_empty() {
                        d.unity = "*".into();
                        d.custom_unity = false;
                    } else {
                        d.custom_unity =
                            !super::editor::unity_ranges(catalog, &d.base).contains(&d.unity);
                    }
                }
            }
            Action::Range(id, value) => {
                let custom = value.is_none();
                let field = id.clone().map(Field::Range).unwrap_or(Field::Unity);
                if let Some(d) = ws.draft_mut() {
                    if let Some(id) = id {
                        if custom {
                            d.custom.insert(id.clone());
                        } else {
                            d.custom.remove(&id);
                        }
                        d.packages.insert(id, value.unwrap_or_default());
                    } else {
                        d.unity = value.unwrap_or_default();
                        d.custom_unity = custom;
                    }
                }
                if custom {
                    ws.focus_input(field);
                }
            }
            Action::Template(id) => self.change_project_template(id, cx),
            Action::Unity(version) => {
                if let Some(ProjectDialog::Create(s)) = &mut self.dialog {
                    s.unity_version = version;
                    self.prepare_project_preview(cx);
                }
            }
            Action::Location(path) => {
                if let Some(ProjectDialog::Create(s)) = &mut self.dialog {
                    s.location = path.into();
                    self.schedule_create_check(cx);
                }
            }
        }
        cx.notify();
    }

    pub(in crate::projects_view) fn template_menu(
        &self,
        c: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let m = self.library.templates.menu.as_ref()?;
        let bounds = w.viewport_size();
        let width = px(if m.actions { 234. } else { 286. }).min(bounds.width - px(14.));
        let export_note = m
            .choices
            .iter()
            .any(|item| matches!(item.action, Action::Export(_)) && item.disabled);
        let extra = if export_note {
            40.
        } else if m.actions && m.choices.len() > 1 {
            13.
        } else {
            0.
        };
        let height = px(14. + extra + 34. * m.choices.len() as f32)
            .min(px(330.))
            .min(bounds.height - px(14.));
        let x = (m.position.x - width + px(if m.actions { 19. } else { 112. }))
            .clamp(px(7.), (bounds.width - width - px(7.)).max(px(7.)));
        let gap = px(22.);
        let y = if m.position.y + height + gap > bounds.height {
            m.position.y - height - gap
        } else {
            m.position.y + gap
        };
        let mut panel = column()
            .id("template-dropdown")
            .absolute()
            .left(x)
            .top(y.max(px(7.)))
            .w(width)
            .max_h(height)
            .rounded(px(11.))
            .shadow_lg()
            .bg(c.card)
            .border_1()
            .border_color(c.border)
            .p(px(6.))
            .overflow_y_scroll()
            .track_scroll(&m.scroll)
            .track_focus(&m.focus)
            .occlude()
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.library.templates.menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, _, cx| {
                let Some(menu) = v.library.templates.menu.as_mut() else {
                    return;
                };
                match e.keystroke.key.as_str() {
                    "escape" => v.library.templates.menu = None,
                    "enter" => {
                        if let Some(i) = menu.active {
                            v.menu_action(i, cx);
                        }
                    }
                    key @ ("up" | "down") => {
                        let n = menu.choices.len();
                        let step = if key == "up" { n - 1 } else { 1 };
                        let mut i = menu.active.unwrap_or(if key == "up" { 0 } else { n - 1 });
                        for _ in 0..n {
                            i = (i + step) % n;
                            if !menu.choices[i].disabled {
                                menu.active = Some(i);
                                menu.scroll.scroll_to_item(i);
                                break;
                            }
                        }
                    }
                    _ => return,
                }
                cx.notify();
                cx.stop_propagation();
            }));
        for (i, item) in m.choices.iter().enumerate() {
            let danger = matches!(item.action, Action::Remove(_));
            if danger && export_note {
                panel = panel.child(
                    div()
                        .text_color(c.warning)
                        .pl(px(11.))
                        .h(px(27.))
                        .text_size(px(11.5))
                        .child("Remove local Unity files to export."),
                );
            }
            if danger {
                panel = panel.child(div().bg(c.border).h(px(1.)).my(px(6.)).flex_shrink_0());
            }
            let ink = if item.disabled {
                c.dim
            } else if danger {
                c.danger
            } else {
                c.text
            };
            panel = panel.child(
                line()
                    .id(("template-option", i))
                    .h(px(34.))
                    .flex_shrink_0()
                    .gap(px(10.))
                    .px(px(11.))
                    .rounded(px(7.))
                    .text_color(ink)
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .when(m.active == Some(i), |d| d.bg(c.hover))
                    .when(!item.disabled, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(c.hover))
                            .on_click(cx.listener(move |v, _, _, cx| v.menu_action(i, cx)))
                    })
                    .when_some(item.icon, |d, icon| d.child(mark(icon, 16., ink)))
                    .child(div().truncate().child(item.label.clone())),
            );
        }
        Some(
            div()
                .id("template-popover")
                .absolute()
                .inset_0()
                .occlude()
                .child(panel),
        )
    }
}
