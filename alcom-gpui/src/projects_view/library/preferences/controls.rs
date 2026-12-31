// SPDX-License-Identifier: MPL-2.0
use super::*;

pub(super) struct Row {
    pub label: String,
    pub hint: String,
    icon: Option<Icon>,
    control: gpui::AnyElement,
    stack_at: f32,
    dimmed: bool,
}

impl Row {
    pub fn new(
        label: impl Into<String>,
        hint: impl Into<String>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            label: label.into(),
            hint: hint.into(),
            icon: None,
            control: control.into_any_element(),
            stack_at: 0.,
            dimmed: false,
        }
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    pub fn stack(mut self, width: f32) -> Self {
        self.stack_at = width;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Language(Language),
    Hub(UnityHubAccessMethod),
    Sync(SyncMode),
    Backup(&'static str),
    Xml(Libxml2MissingAction),
}
impl Choice {
    pub(super) fn backup(d: &SettingsData) -> Self {
        let current = crate::settings_surface::BACKUP_FORMATS
            .into_iter()
            .find(|&f| f == d.backup_format)
            .unwrap_or("default");
        Self::Backup(current)
    }
    pub(super) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Language(l) => match l {
                Language::En => "English",
                Language::Es => "Español",
                Language::De => "Deutsch",
                Language::Ja => "日本語",
                Language::Ko => "한국어",
                Language::Fr => "Français",
                Language::Ru => "Русский",
                Language::ZhHans => "简体中文",
                Language::ZhHant => "繁體中文",
            },
            Self::Hub(UnityHubAccessMethod::ReadConfig) => {
                lang.ui("settings.read_hub_configuration")
            }
            Self::Hub(UnityHubAccessMethod::CallHub) => lang.ui("settings.run_hub_in_background"),
            Self::Hub(UnityHubAccessMethod::CallCli) => lang.ui("settings.use_unity_cli"),
            Self::Sync(SyncMode::ProjectsUnion) => lang.ui("settings.preserve_removed_projects"),
            Self::Sync(SyncMode::TrustLitedb) => lang.ui("settings.use_the_vcc_list"),
            Self::Sync(SyncMode::AskForUser) => lang.ui("settings.ask_when_lists_differ"),
            Self::Backup("zip-store") => lang.ui("settings.zip_uncompressed"),
            Self::Backup("zip-fast") => lang.ui("settings.zip_low_compression"),
            Self::Backup("zip-best") => lang.ui("settings.zip_high_compression"),
            Self::Backup(_) => lang.ui("settings.zip_default"),
            Self::Xml(Libxml2MissingAction::Ask) => lang.ui("settings.ask_every_time"),
            Self::Xml(Libxml2MissingAction::UseBundled) => lang.ui("settings.use_bundled_library"),
            Self::Xml(Libxml2MissingAction::Ignore) => lang.ui("common.continue_anyway"),
        }
    }
    pub fn hint(self, lang: Language) -> &'static str {
        match self {
            Self::Language(_) => lang.ui("settings.language_hint"),
            Self::Hub(UnityHubAccessMethod::ReadConfig) => lang.ui("settings.read_hub_hint"),
            Self::Hub(UnityHubAccessMethod::CallHub) => lang.ui("settings.call_hub_hint"),
            Self::Hub(UnityHubAccessMethod::CallCli) => lang.ui("settings.cli_hint"),
            Self::Sync(SyncMode::ProjectsUnion) => lang.ui("settings.preserve_hint"),
            Self::Sync(SyncMode::TrustLitedb) => lang.ui("settings.vcc_hint"),
            Self::Sync(SyncMode::AskForUser) => lang.ui("settings.sync_prompt_hint"),
            Self::Backup("zip-store") => lang.ui("settings.uncompressed_hint"),
            Self::Backup("zip-fast") => lang.ui("settings.fast_hint"),
            Self::Backup("zip-best") => lang.ui("settings.best_hint"),
            Self::Backup(_) => lang.ui("settings.default_compression_hint"),
            Self::Xml(_) => lang.ui("settings.some_older_unity_editors_need_library"),
        }
    }
    fn apply(self, screen: &mut SettingsScreen) {
        match self {
            Self::Language(l) => screen.set_language(l.code().into()),
            Self::Hub(m) => screen.set_unity_hub_access_method(m),
            Self::Sync(m) => screen.set_project_list_sync_mode(m),
            Self::Backup(fmt) => screen.set_backup_format(fmt.into()),
            Self::Xml(m) => screen.set_libxml2_missing_action(m),
        }
    }
}

pub(super) struct Menu {
    choices: Vec<Choice>,
    current: Choice,
    selected: usize,
    at: Point<Pixels>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Page {
    pub(super) fn panel_frame(self) -> Div {
        let Self { c, s } = self;
        column()
            .flex_shrink_0()
            .bg(c.card)
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .px(px(if s.inner <= 530. {
                13.
            } else if s.inner <= 800. {
                16.
            } else {
                21.
            }))
    }

    pub(super) fn panel(self, rows: Vec<Row>) -> Div {
        let Self { c, s } = self;
        self.panel_frame()
            .children(rows.into_iter().enumerate().map(|(i, r)| {
                if r.label.is_empty() {
                    return line()
                        .flex_shrink_0()
                        .when(i > 0, |d| d.border_t_1().border_color(c.border))
                        .py(px(if s.compact { 9. } else { 14. }))
                        .child(r.control);
                }
                let stacked = s.inner <= r.stack_at;
                let mobile = s.inner <= 530.;
                let label = column()
                    .gap(px(3.))
                    .when(!stacked, |d| d.flex_1())
                    .child(
                        div()
                            .text_size(px(if mobile { 13.5 } else { 14. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.label),
                    )
                    .when(!r.hint.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(c.sub)
                                .line_height(px(19.))
                                .max_w(px(490.))
                                .child(r.hint),
                        )
                    });
                let body = if stacked { column() } else { line() };
                body.flex_shrink_0()
                    .when(r.dimmed, |d| d.opacity(0.62))
                    .gap(px(if mobile { 8. } else { 14. }))
                    .min_h(px(if mobile {
                        52.
                    } else if s.compact {
                        48.
                    } else {
                        60.
                    }))
                    .py(px(if mobile {
                        11.
                    } else if s.compact {
                        9.
                    } else {
                        13.
                    }))
                    .when(i > 0, |d| d.border_t_1().border_color(c.border))
                    .when_some(r.icon.filter(|_| !mobile), |d, icon| {
                        d.child(
                            line()
                                .justify_center()
                                .size(px(38.))
                                .flex_shrink_0()
                                .rounded(px(10.))
                                .bg(c.wash)
                                .child(mark(icon, 20., c.accent)),
                        )
                    })
                    .child(label)
                    .child(r.control)
            }))
    }

    pub(super) fn toggle(
        self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<ProjectsView>,
        change: impl Fn(&mut ProjectsView, bool, &mut Context<ProjectsView>) + 'static,
    ) -> Stateful<Div> {
        switch(self.c, enabled)
            .id(id)
            .control(label, self.c)
            .role(gpui::Role::Switch)
            .when(enabled, |d| d.keyboard_outline(self.c.on_accent))
            .aria_toggled(enabled.into())
            .debug_selector(move || id.into())
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| {
                change(v, !enabled, cx);
                cx.notify();
            }))
    }

    pub(super) fn select(
        self,
        key: &'static str,
        current: Choice,
        choices: impl IntoIterator<Item = Choice>,
        cx: &mut Context<ProjectsView>,
    ) -> Row {
        let Self { c, s } = self;
        let label = c.language.ui(key);
        let choices = choices.into_iter().collect::<Vec<_>>();
        let width = match current {
            Choice::Language(_) => 113.,
            Choice::Hub(_) => 210.,
            Choice::Sync(_) => 228.,
            Choice::Backup(_) => 232.,
            Choice::Xml(_) => 179.,
        };
        let control = line()
            .id(key)
            .control(label, c)
            .aria_value(current.label(c.language))
            .debug_selector(move || Language::En.ui(key).into())
            .flex_shrink_0()
            .min_h(px(s.control))
            .px(px(12.))
            .gap(px(8.))
            .when(s.inner > 530., |d| {
                d.min_w(px(width)).max_w(px(s.inner * 0.5))
            })
            .justify_between()
            .border_1()
            .border_color(c.border)
            .rounded(px(9.))
            .bg(c.field)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(move |d| d.border_color(c.dim))
            .child(
                div()
                    .min_w_0()
                    .line_height(px(16.))
                    .line_clamp(2)
                    .child(current.label(c.language)),
            )
            .child(mark(Icon::ChevronDown, 14., c.sub))
            .on_click(cx.listener(move |v, e: &gpui::ClickEvent, w, cx| {
                let focus = cx.focus_handle();
                focus.focus(w, cx);
                let selected = choices
                    .iter()
                    .position(|&x| x == current)
                    .unwrap_or_default();
                v.library.preferences.menu = Some(Menu {
                    choices: choices.clone(),
                    current,
                    selected,
                    at: e.position(),
                    focus,
                    scroll: ScrollHandle::new(),
                });
                cx.notify();
            }));
        Row::new(label, current.hint(c.language), control).stack(530.)
    }
}

impl ProjectsView {
    fn choose_setting(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        self.library.preferences.menu = None;
        choice.apply(self.settings_form_mut().unwrap());
        w.blur(cx);
        cx.notify();
    }

    pub(super) fn preferences_menu(
        &self,
        c: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let m = self.library.preferences.menu.as_ref()?;
        let viewport = w.viewport_size();
        let max_label = m
            .choices
            .iter()
            .map(|choice| style::label_width(w, choice.label(c.language), 13.))
            .fold(0f32, f32::max);
        let width = px((max_label + 55.).max(258.)).min(viewport.width - px(14.));
        let height = px(m.choices.len() as f32 * 34. + 14.).min(viewport.height - px(14.));
        let x =
            (m.at.x - width + px(94.)).clamp(px(7.), (viewport.width - width - px(7.)).max(px(7.)));
        let y = if m.at.y + height + px(22.) > viewport.height {
            m.at.y - height - px(22.)
        } else {
            m.at.y + px(22.)
        };
        Some(
            column()
                .id("setting-choices")
                .role(gpui::Role::Menu)
                .aria_label(c.language.ui("settings.settings_choices"))
                .absolute()
                .left(x)
                .top(y.max(px(7.)))
                .w(width)
                .max_h(height)
                .p(px(6.))
                .bg(c.card)
                .border_1()
                .border_color(c.border)
                .rounded(px(10.))
                .shadow_lg()
                .track_focus(&m.focus)
                .occlude()
                .overflow_y_scroll()
                .track_scroll(&m.scroll)
                .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                    v.library.preferences.menu = None;
                    cx.notify();
                }))
                .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, w, cx| {
                    let Some(menu) = v.library.preferences.menu.as_mut() else {
                        return;
                    };
                    let n = menu.choices.len();
                    match e.keystroke.key.as_str() {
                        "down" | "up" => {
                            menu.selected = (menu.selected
                                + if e.keystroke.key == "down" { 1 } else { n - 1 })
                                % n;
                            menu.scroll.scroll_to_item(menu.selected);
                        }
                        "enter" | "space" => {
                            let choice = menu.choices[menu.selected];
                            v.choose_setting(choice, w, cx);
                        }
                        "escape" | "tab" => {
                            v.library.preferences.menu = None;
                            w.blur(cx);
                        }
                        _ => return,
                    }
                    cx.notify();
                    cx.stop_propagation();
                }))
                .children(m.choices.iter().copied().enumerate().map(|(i, choice)| {
                    let active = choice == m.current;
                    line()
                        .id(("settings-choice", i))
                        .role(gpui::Role::MenuItem)
                        .aria_label(choice.label(c.language))
                        .aria_selected(active)
                        .when(m.selected == i, |d| d.aria_active_descendant())
                        .debug_selector(move || choice.label(Language::En).into())
                        .justify_between()
                        .h(px(34.))
                        .px(px(9.))
                        .flex_shrink_0()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(if active { c.accent } else { c.text })
                        .when(i == m.selected, |d| d.bg(c.wash))
                        .hover(move |d| d.bg(c.hover))
                        .child(choice.label(c.language))
                        .when(active, |d| d.child(mark(Icon::Check, 15., c.accent)))
                        .on_click(cx.listener(move |v, _, w, cx| v.choose_setting(choice, w, cx)))
                })),
        )
    }
}
