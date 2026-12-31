// SPDX-License-Identifier: MPL-2.0
use super::*;
use gpui::{Rgba, relative};

fn bar(width: f32, height: f32, color: Rgba) -> Div {
    div()
        .w(relative(width))
        .h(px(height))
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
}

impl Page {
    pub(super) fn previews(self, v: &ProjectsView, cx: &mut Context<ProjectsView>) -> Div {
        let Self { c, s } = self;
        let gap = if s.inner <= 380. {
            6.
        } else if s.inner <= 650. {
            9.
        } else if s.inner <= 800. {
            12.
        } else {
            16.
        };
        let width = (s.inner - 2. * gap) / 3. - 2.;
        let pad = width * 0.05;
        let cover_height = if s.inner <= 530. {
            width * 0.51
        } else if s.inner <= 650. {
            width * 0.43
        } else if s.compact {
            (width * 0.32).clamp(80., 113.)
        } else {
            (width * 0.39).clamp(99., 142.)
        };
        let projects = match &v.state {
            ProjectListState::Loaded(data) => data.projects(),
            _ => &[],
        };
        let artwork = |i: usize, height: f32| {
            if let Some(p) = projects.get(i) {
                v.preview_artwork(p, height, width)
            } else {
                // An empty library still illustrates the three layouts.
                line()
                    .justify_center()
                    .w_full()
                    .h(px(height))
                    .bg([c.tint, c.wash, c.hover][i])
                    .child(mark(
                        [Icon::Box, Icon::UserRound, Icon::Layers][i],
                        (height * 0.56).min(17.),
                        c.accent,
                    ))
            }
        };
        let layouts = [
            (
                LibraryView::Gallery,
                self.c.language.ui("common.gallery"),
                Icon::LayoutGrid,
            ),
            (
                LibraryView::List,
                self.c.language.ui("common.list"),
                Icon::List,
            ),
            (
                LibraryView::Split,
                self.c.language.ui("common.split"),
                Icon::Columns2,
            ),
        ];
        line()
            .gap(px(gap))
            .children(layouts.map(|(layout, name, glyph)| {
                let selected = v.library.prefs.view == layout;
                let ink = if selected { c.accent } else { c.text };
                let muted = c.soft.blend(c.sub.opacity(0.36));
                let split = layout == LibraryView::Split;
                let gallery = layout == LibraryView::Gallery;
                let h = width * 0.014;
                let rail = v.library.prefs.collapsed;
                let nav = column()
                    .rounded_l(px(6.))
                    .bg(c.nav)
                    .border_r_1()
                    .border_color(c.border)
                    .h_full()
                    .w(relative(if rail { 0.09 } else { 0.2 }))
                    .px(px(width * if rail { 0.03 } else { 0.035 }))
                    .pt(px(pad))
                    .gap(px(width * 0.03))
                    .child(
                        bar(1., h, c.accent).relative().child(
                            div()
                                .absolute()
                                .inset(px(-h * 0.65))
                                .rounded_full()
                                .bg(c.wash),
                        ),
                    )
                    .child(bar(1., h, muted))
                    .child(bar(0.72, h, muted));
                let py = width * if s.compact { 0.03 } else { 0.04 };
                let tools_gap = width * if s.compact { 0.02 } else { 0.035 };
                let row_gap = width * 0.011;
                let available = cover_height - 2. - 2. * py - width * 0.03 - tools_gap;
                let row_h = ((available - 2. * row_gap) / 3.).max(3.);
                let cover = if s.inner <= 530. {
                    width * if s.compact { 0.15 } else { 0.21 }
                } else if s.inner <= 650. {
                    width * if s.compact { 0.12 } else { 0.17 }
                } else if s.compact {
                    (width * 0.10).clamp(22., 40.)
                } else {
                    (width * 0.135).clamp(30., 49.)
                };
                let mut mini = if gallery {
                    line().gap(px(width * 0.02)).flex_1()
                } else {
                    column().gap(px(row_gap)).flex_1()
                };
                for i in 0..3 {
                    let card = if gallery {
                        column()
                            .flex_1()
                            .child(artwork(i, cover))
                            .child(bar(0.60, h, muted).m(px(width * 0.02)))
                    } else {
                        line()
                            .h(px(row_h))
                            .pr(px(width * 0.02))
                            .gap(px(width * 0.02))
                            .child(
                                div()
                                    .w(relative(if split { 0.35 } else { 0.20 }))
                                    .child(artwork(i, row_h)),
                            )
                            .child(bar(0.36, h, muted))
                            .when(!split, |d| d.child(bar(0.14, h, muted).ml_auto()))
                    };
                    mini = mini.child(
                        card.rounded(px(width * 0.016))
                            .overflow_hidden()
                            .bg(if split && i == 0 { c.tint } else { c.soft }),
                    );
                }
                if split {
                    mini = line()
                        .items_start()
                        .gap(px(width * 0.02))
                        .child(mini.flex_none().w(relative(0.42)))
                        .child(
                            column()
                                .flex_1()
                                .h(px(available))
                                .bg(c.soft)
                                .rounded(px(width * 0.016))
                                .child(artwork(0, available * 0.70))
                                .child(bar(0.6, h, muted).m(px(width * 0.02))),
                        );
                }
                let preview = line()
                    .h(px(cover_height))
                    .border_1()
                    .border_color(c.border)
                    .rounded(px(6.))
                    .bg(c.base)
                    .child(nav)
                    .child(
                        column()
                            .flex_1()
                            .h_full()
                            .px(px(width * 0.04))
                            .py(px(py))
                            .gap(px(tools_gap))
                            .child(
                                line()
                                    .justify_between()
                                    .child(bar(0.31, width * 0.019, c.sub))
                                    .child(bar(0.16, width * 0.03, c.accent)),
                            )
                            .child(mini),
                    );
                let label = line()
                    .gap(px(if s.inner <= 530. {
                        2.
                    } else if s.inner <= 650. {
                        5.
                    } else {
                        8.
                    }))
                    .py(px(if s.compact || s.inner <= 530. {
                        9.
                    } else {
                        12.
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .text_size(px(if s.inner <= 380. {
                        12.
                    } else if s.inner <= 650. {
                        13.
                    } else {
                        14.
                    }))
                    .when(s.inner > 530., |d| d.child(mark(glyph, 16., ink)))
                    .child(name)
                    .child(
                        line()
                            .justify_center()
                            .ml_auto()
                            .size(px(if s.inner <= 530. { 15. } else { 17. }))
                            .rounded_full()
                            .border_1()
                            .border_color(if selected { c.accent } else { c.dim })
                            .when(selected, |d| {
                                d.bg(c.accent).child(mark(Icon::Check, 13., c.on_accent))
                            }),
                    );
                column()
                    .id(("preview", layout as usize))
                    .control(name, c)
                    .aria_toggled(selected.into())
                    .debug_selector(move || name.into())
                    .flex_1()
                    .cursor_pointer()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if selected { c.accent } else { c.border })
                    .bg(if selected {
                        c.card.blend(c.accent.opacity(0.07))
                    } else {
                        c.card
                    })
                    .when(!selected, |d| d.hover(move |d| d.border_color(c.sub)))
                    .pt(px(pad))
                    .px(px(pad))
                    .child(preview)
                    .child(label)
                    .when(selected, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(11.))
                                .border_1()
                                .border_color(c.accent),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.set_layout(layout, cx)))
            }))
    }

    fn tabs_control(self, buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
        let Self { c, s } = self;
        line()
            .gap(px(2.))
            .rounded(px(9.))
            .p(px(3.))
            .border_1()
            .border_color(c.border)
            .bg(c.field)
            .children(buttons.into_iter().map(|d| {
                d.when(s.inner <= 530., |d| d.px(px(9.)).text_size(px(12.)))
                    .when(s.inner <= 380., |d| d.flex_1())
            }))
    }

    pub(super) fn interface(
        self,
        v: &ProjectsView,
        d: &SettingsData,
        cx: &mut Context<ProjectsView>,
    ) -> Vec<Row> {
        let Self { c, s } = self;
        let prefs = &v.library.prefs;
        let tab = |label: &'static str, selected: bool| {
            c.button(
                label,
                label,
                None,
                if selected { Tone::Active } else { Tone::Bare },
                s.control - 8.,
            )
            .aria_toggled(selected.into())
            .debug_selector(move || label.into())
            .text_size(px(13.))
        };
        let themes = self.tabs_control(
            [
                (ThemeMode::System, self.c.language.ui("common.system")),
                (ThemeMode::Light, self.c.language.ui("common.light")),
                (ThemeMode::Dark, self.c.language.ui("common.dark")),
            ]
            .map(|(mode, name)| {
                tab(name, mode == v.theme_mode())
                    .on_click(cx.listener(move |v, _, _, cx| v.apply_library_theme(mode, cx)))
            }),
        );
        let accents = line()
            .gap(px(4.))
            .when(s.inner > 380. && v.setup.is_none(), |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(c.sub)
                        .mr(px(6.))
                        .child(format!("{:?}", prefs.accent)),
                )
            })
            .children(
                [
                    LibraryAccent::Mint,
                    LibraryAccent::Blue,
                    LibraryAccent::Lilac,
                ]
                .map(|color| {
                    let palette = Palette::new(v.theme_state.theme().is_dark, color);
                    let selected = color == prefs.accent;
                    line()
                        .id(("settings-accent", color as usize))
                        .control(
                            self.c.language.message(
                                "library.accent_label",
                                crate::i18n::Values::new()
                                    .var("color", (color.label(self.c.language)).to_string()),
                            ),
                            c,
                        )
                        .aria_toggled(selected.into())
                        .debug_selector(move || format!("{color:?}"))
                        .cursor_pointer()
                        .size(px(29.))
                        .rounded_full()
                        .border_1()
                        .border_color(if selected { palette.accent } else { c.card })
                        .hover(move |d| d.border_color(palette.accent))
                        .justify_center()
                        .child(
                            line()
                                .size(px(23.))
                                .rounded_full()
                                .justify_center()
                                .bg(palette.accent)
                                .when(selected, |d| {
                                    d.child(mark(Icon::Check, 15., palette.on_accent))
                                }),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.library.prefs.accent = color;
                            v.store_preferences(cx);
                            cx.notify();
                        }))
                }),
            );
        let density = self.tabs_control(
            [
                (false, self.c.language.ui("common.comfortable")),
                (true, self.c.language.ui("common.compact")),
            ]
            .map(|(compact, name)| {
                tab(name, compact == s.compact).on_click(cx.listener(move |v, _, _, cx| {
                    v.settings_form_mut().unwrap().set_gui_compact(compact);
                    cx.notify();
                }))
            }),
        );
        let language = self.select(
            self.c.language.ui("common.language"),
            Choice::Language(v.language),
            Language::ALL.map(Choice::Language),
            cx,
        );
        let mut rows = vec![
            Row::new(self.c.language.ui("common.theme"), "", themes).stack(380.),
            Row::new(self.c.language.ui("common.accent_color"), "", accents),
            Row::new(self.c.language.ui("common.density"), "", density).stack(380.),
            if v.setup.is_some() {
                Row::new(
                    self.c.language.ui("library.project_covers"),
                    self.c.language.ui("settings.covers_hint"),
                    self.covers_toggle(prefs, cx),
                )
            } else {
                Row::new(
                    self.c.language.ui("library.collapse_sidebar"),
                    self.c.language.ui("settings.sidebar_hint"),
                    self.toggle(
                        "collapse-settings",
                        self.c.language.ui("library.collapse_sidebar"),
                        prefs.collapsed,
                        cx,
                        |v, on, cx| {
                            v.library.prefs.collapsed = on;
                            v.store_preferences(cx);
                        },
                    ),
                )
            },
            Row::new(
                self.c.language.ui("settings.animations"),
                "",
                self.toggle(
                    "animations",
                    self.c.language.ui("settings.animations"),
                    d.gui_animation,
                    cx,
                    |v, on, _| v.settings_form_mut().unwrap().set_gui_animation(on),
                ),
            ),
        ];
        if v.setup.is_some() {
            rows.insert(0, language);
        } else {
            rows.push(language);
        }
        rows
    }

    pub(super) fn covers_toggle(
        self,
        prefs: &ProjectLibrary,
        cx: &mut Context<ProjectsView>,
    ) -> impl IntoElement {
        self.toggle(
            "settings-covers",
            self.c.language.ui("library.project_covers"),
            !prefs.hide_covers,
            cx,
            |v, on, cx| {
                v.library.prefs.hide_covers = !on;
                v.store_preferences(cx);
            },
        )
    }
}
