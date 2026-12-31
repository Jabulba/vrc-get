// SPDX-License-Identifier: MPL-2.0

//! Native Settings. The page owns navigation, search and overlays. The
//! existing SettingsScreen still owns the editable data and operations.
mod appearance;
mod controls;
mod dialogs;
mod sections;
#[cfg(test)]
mod tests;
mod wizard;

use super::*;
use crate::settings_surface::SettingsLoad;
use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::operations::settings::TauriSyncWithLitedbMode as SyncMode;
use controls::{Choice, Menu, Row};
use dialogs::Confirmation;
use resources::{column, line, switch};
use style::{Tone, mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Appearance,
    Unity,
    Projects,
    Packages,
    System,
    About,
}

impl Tab {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Unity,
        Self::Projects,
        Self::Packages,
        Self::System,
        Self::About,
    ];

    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Appearance => lang.ui("common.appearance"),
            Self::Unity => "Unity",
            Self::Projects => lang.ui("common.projects"),
            Self::Packages => lang.ui("common.packages"),
            Self::System => lang.ui("common.system"),
            Self::About => lang.ui("common.about"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Appearance => Icon::Palette,
            Self::Unity => Icon::Box,
            Self::Projects => Icon::Folder,
            Self::Packages => Icon::Package,
            Self::System => Icon::Monitor,
            Self::About => Icon::Info,
        }
    }
}

#[derive(Default)]
pub(in crate::projects_view) struct Workspace {
    pub(in crate::projects_view) query: String,
    pub(in crate::projects_view) search: Option<FocusHandle>,
    tab: Tab,
    scroll: ScrollHandle,
    menu: Option<Menu>,
    confirm: Option<Confirmation>,
    pub(super) focus: Option<FocusHandle>,
    license: Option<usize>,
    busy: bool,
    rechecking_hub: bool,
}

impl Workspace {
    pub(super) fn blocks_navigation(&self) -> bool {
        self.confirm.is_some() || self.busy
    }
}

#[derive(Clone, Copy)]
struct Page {
    c: Palette,
    s: Size,
}

impl ProjectsView {
    pub(in crate::projects_view) fn set_settings_search(
        &mut self,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.preferences;
        ws.query = value.into();
        ws.menu = None;
        ws.scroll.set_offset(Default::default());
        self.library.query_selected = false;
        cx.notify();
    }

    pub(in crate::projects_view) fn focus_settings_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.library.preferences;
        if ws.confirm.is_some()
            || self
                .settings
                .as_ref()
                .is_none_or(|s| s.dialog.is_some() || s.licenses_open)
        {
            return;
        }
        ws.menu = None;
        ws.search
            .get_or_insert_with(|| cx.focus_handle())
            .focus(window, cx);
        cx.notify();
    }

    pub(super) fn open_editor_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings(cx);
        self.settings_tab(Tab::Unity, cx);
    }

    fn settings_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.library.preferences.tab = tab;
        self.settings.as_mut().unwrap().licenses_open = false;
        self.set_settings_search("", cx);
    }

    pub(in crate::projects_view) fn settings_body(
        &mut self,
        c: Palette,
        mut s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.watch_settings(cx);
        let screen = self.settings.as_ref().unwrap();
        let ws = &mut self.library.preferences;
        let search = ws.search.get_or_insert_with(|| cx.focus_handle()).clone();
        let width = s.inner.min(1200.);
        let inset = if width > 800. { 6. } else { 0. };
        s.inner = width - inset * 2.;
        let page = Page { c, s };
        let mut root = column()
            .w(px(width))
            .mx_auto()
            .px(px(inset))
            .h_full()
            .text_color(c.text)
            .text_size(px(14.))
            .line_height(px(20.));
        if screen.licenses_open {
            return root.child(page.licenses(self, cx));
        }
        let heading = page.heading(self, search, window, cx);
        root = root.child(heading).child(page.tabs(self, cx));
        let body = column()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(s.pad))
            .scroll_controls(&self.library.preferences.scroll);
        let body = match &screen.load {
            SettingsLoad::Loaded(data) => {
                let groups = page.sections(self, data, cx);
                if groups.is_empty() {
                    body.child(
                        column()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap(px(11.))
                            .text_center()
                            .child(mark(Icon::FolderSearch, 32., c.sub))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(18.))
                                    .child(c.language.ui("settings.no_matching_settings")),
                            )
                            .child(
                                div().text_color(c.sub).child(
                                    c.language
                                        .ui("settings.try_a_different_setting_or_category"),
                                ),
                            )
                            .child(
                                c.button(
                                    "clear-settings",
                                    c.language.ui("settings.clear_search"),
                                    Some(Icon::X),
                                    Tone::Solid,
                                    s.control,
                                )
                                .on_click(cx.listener(
                                    |v, _, w, cx| {
                                        v.set_settings_search("", cx);
                                        v.focus_settings_search(w, cx);
                                    },
                                )),
                            ),
                    )
                } else {
                    body.children(groups)
                }
            }
            SettingsLoad::Failed(err) => body.child(
                column()
                    .mt(px(32.))
                    .gap(px(14.))
                    .items_center()
                    .child(err.clone())
                    .child(
                        c.button(
                            "retry-settings",
                            c.language.ui("common.retry"),
                            Some(Icon::RefreshCw),
                            Tone::Solid,
                            s.control,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.settings.as_mut().unwrap().load();
                            cx.notify();
                        })),
                    ),
            ),
            _ => body.child(
                div()
                    .mt(px(28.))
                    .text_color(c.sub)
                    .child(c.language.ui("setup.loading_settings")),
            ),
        };
        root.child(body)
    }

    fn path_warning(&self, key: &'static str) -> String {
        match key {
            "settings:warning:whitespace" => self.language.ui("settings.spaces_warning").into(),
            "settings:warning:non-ascii" => self.language.ui("settings.non_ascii_warning").into(),
            "settings:warning:in-app-data" => self.language.ui("settings.appdata_warning").into(),
            _ => self
                .env
                .locales
                .translate_rich(self.language, key, &Values::new())
                .to_plain_text(),
        }
    }

    fn watch_settings(&mut self, cx: &mut Context<Self>) {
        let screen = self.settings_form().unwrap();
        if self.library.preferences.rechecking_hub && !screen.refreshing() {
            let found = screen.load.data().map(|data| !data.unity_hub.is_empty());
            self.library.preferences.rechecking_hub = false;
            if let Some(found) = found {
                if !found {
                    self.push_toast(
                        ToastKind::Warning,
                        self.language.ui("editors.unity_hub_not_found"),
                        cx,
                    );
                } else {
                    self.push_toast(
                        ToastKind::Success,
                        self.language.ui("settings.unity_hub_detected"),
                        cx,
                    );
                }
            }
        }
        let screen = self.settings_form_mut().unwrap();
        if screen.listener.is_none() {
            let changed = screen.changed.clone();
            screen.listener = Some(cx.spawn(async move |view, cx| {
                loop {
                    changed.notified().await;
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    fn run_setup(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.take().unwrap();
        self.library.query_selected = false;
        self.setup = Some(SetupScreen::from_settings(settings));
        cx.notify();
    }
}

impl Page {
    fn heading(
        self,
        v: &ProjectsView,
        search: FocusHandle,
        w: &Window,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let Self { c, s } = self;
        let small = s.inner <= 530.;
        let title = div()
            .font_weight(FontWeight::BOLD)
            .flex_shrink_0()
            .text_size(px(if s.pad <= 15. {
                25.
            } else if s.compact {
                26.
            } else {
                30.
            }))
            .line_height(px(if s.compact || s.pad <= 15. { 31. } else { 36. }))
            .child(self.c.language.ui("common.settings"));
        let area = v.workspace_search(search, c, s, w, cx);
        let config = v.env.config.get();
        let links = v
            .settings
            .as_ref()
            .unwrap()
            .global()
            .should_install_deep_link;
        let resume =
            crate::setup::SetupNav::resume(&config, links).is_some_and(|nav| !nav.is_initial());
        let run = c
            .button(
                "run-setup",
                if resume {
                    self.c.language.ui("settings.resume_setup")
                } else {
                    self.c.language.ui("settings.run_setup")
                },
                Some(Icon::Sparkles),
                Tone::Solid,
                s.control,
            )
            .flex_shrink_0()
            .debug_selector(|| "run-setup".into())
            .on_click(cx.listener(|v, _, _, cx| v.run_setup(cx)));
        let row = line().gap(px(12.)).child(title);
        if small {
            column()
                .gap(px(12.))
                .flex_shrink_0()
                .mb(px(12.))
                .child(row.justify_between().flex_wrap().child(run))
                .child(line().child(area))
        } else {
            row.flex_shrink_0()
                .mb(px(if s.compact { 7. } else { 15. }))
                .child(line().flex_1().min_w_0().justify_end().child(area))
                .child(run)
        }
    }

    fn tabs(self, v: &ProjectsView, cx: &mut Context<ProjectsView>) -> Div {
        let Self { c, s } = self;
        let grid = s.inner <= 530.;
        let nav = |tab: Tab| {
            let ws = &v.library.preferences;
            let active = ws.query.trim().is_empty() && ws.tab == tab;
            let ink = if active { c.accent } else { c.sub };
            line()
                .id(("settings-tab", tab as usize))
                .control(tab.label(c.language), c)
                .role(gpui::Role::Tab)
                .aria_selected(active)
                .gap(px(7.))
                .justify_center()
                .debug_selector(move || format!("settings-{}", tab.label(Language::En)))
                .text_color(ink)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if grid {
                    13.
                } else if s.inner <= 800. {
                    13.5
                } else {
                    14.
                }))
                .when(grid, |d| {
                    d.flex_1()
                        .h(px(33.))
                        .rounded(px(6.))
                        .when(active, |d| d.bg(c.wash))
                })
                .when(!grid, |d| {
                    d.h(px(49.))
                        .px(px(1.))
                        .mb(px(-1.))
                        .border_b_2()
                        .border_color(if active {
                            c.accent
                        } else {
                            c.border.opacity(0.)
                        })
                })
                .when(!active, |d| d.hover(move |d| d.text_color(c.text)))
                .when(s.inner > 650., |d| d.child(mark(tab.icon(), 16., ink)))
                .child(tab.label(c.language))
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| v.settings_tab(tab, cx)))
        };
        if grid {
            column()
                .flex_shrink_0()
                .border_1()
                .border_color(c.border)
                .bg(c.field)
                .rounded(px(10.))
                .p(px(4.))
                .gap(px(3.))
                .children(
                    Tab::ALL
                        .chunks(3)
                        .map(|tabs| line().gap(px(3.)).children(tabs.iter().copied().map(nav))),
                )
        } else {
            line()
                .flex_shrink_0()
                .border_b_1()
                .border_color(c.border)
                .when(s.inner <= 800., |d| d.justify_between())
                .when(s.inner > 800., |d| d.gap(px((s.inner * 0.035).min(42.))))
                .children(Tab::ALL.map(nav))
        }
    }
}
