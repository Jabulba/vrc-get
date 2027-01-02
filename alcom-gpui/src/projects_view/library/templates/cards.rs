// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{Image, ImageFormat, ObjectFit, StyledImage, img};
use std::sync::LazyLock;

static WORLDS: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("worlds.png").to_vec(),
    ))
});
static AVATARS: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("avatars.png").to_vec(),
    ))
});

fn glyph(kind: Kind) -> Icon {
    match kind {
        Kind::World => Icon::Globe,
        Kind::Avatar => Icon::UserRound,
        Kind::Blank => Icon::Box,
    }
}

pub(super) fn symbol(kind: Kind, c: Palette, small: bool) -> Div {
    let (dark, light) = match kind {
        Kind::World => (0x62ddc6, 0x007875),
        Kind::Avatar => (0xc1a0ff, 0x7645c9),
        Kind::Blank => (0x90b5ff, 0x385fd7),
    };
    let ink = rgb(if c.base.r < 0.5 { dark } else { light });
    line()
        .justify_center()
        .size(px(if small { 30. } else { 36. }))
        .flex_shrink_0()
        .rounded(px(10.))
        .bg(ink.opacity(0.12))
        .child(mark(glyph(kind), if small { 18. } else { 21. }, ink))
}

fn picture(kind: Kind, covers: bool, small: bool) -> Div {
    let cover = match kind {
        Kind::World if covers => Some(WORLDS.clone()),
        Kind::Avatar if covers => Some(AVATARS.clone()),
        _ => None,
    };
    let area = div()
        .absolute()
        .inset_0()
        .rounded(px(12.))
        .overflow_hidden()
        .bg(rgb(0x242b39));
    if let Some(image) = cover {
        area.child(
            img(image)
                .size_full()
                .absolute()
                .rounded(px(12.))
                .object_fit(ObjectFit::Cover),
        )
    } else {
        area.flex()
            .items_center()
            .when(!small, |d| {
                d.justify_end().pr(gpui::relative(0.14)).pb(px(12.))
            })
            .when(small, |d| d.justify_center())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(12.))
                    .bg(linear_gradient(
                        115.,
                        linear_color_stop(rgba(0x242c3f35), 0.),
                        linear_color_stop(rgba(0x5669898a), 1.),
                    )),
            )
            .child(
                svg()
                    .data(include_bytes!("grid.svg"))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .text_color(rgba(0xafbcda29)),
            )
            .child(
                svg()
                    .data(&crate::projects::icons::svg_bytes_with_width(
                        glyph(kind),
                        rgb(0xadbde2),
                        1.1,
                    ))
                    .size(px(65.))
                    .text_color(rgb(0xadbde2)),
            )
    }
}

fn cover_button(id: &'static str) -> Stateful<Div> {
    line()
        .id(id)
        .justify_center()
        .size(px(30.))
        .flex_shrink_0()
        .rounded(px(8.))
        .cursor_pointer()
        .bg(rgba(0x101621b0))
        .hover(|d| d.bg(rgba(0x101621ee)))
}

impl ProjectsView {
    fn template_star(
        &self,
        entry: &Entry,
        star: bool,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let overlay = entry.category() == Category::Builtin;
        let id = entry.info.id.clone();
        let button = if overlay {
            cover_button("template-star").control(c.language.ui("templates.favorite"), c)
        } else {
            c.button("template-star", "", None, Tone::Bare, 28.)
        };
        button
            .debug_selector(|| format!("template-star-{id}"))
            .aria_label(c.language.message(
                "library.favorite",
                Values::new().var("name", entry.info.display_name.to_string()),
            ))
            .aria_toggled(star.into())
            .child(collection::favorite_icon(
                star,
                if overlay { rgb(0xffffff) } else { c.sub },
                17.,
            ))
            .on_click(cx.listener(move |v, _, _, cx| {
                let screen = v.packages.as_mut().unwrap();
                if !screen.template_busy() {
                    screen.toggle_favorite(id.clone(), !star);
                    cx.notify();
                }
            }))
    }

    fn use_template(
        &self,
        entry: &Entry,
        overlay: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = entry.info.id.clone();
        let button = if overlay {
            cover_button("start-template")
                .control(c.language.ui("common.new_project"), c)
                .child(mark(Icon::Plus, 17., rgb(0xffffff)))
        } else {
            c.button(
                "start-template",
                c.language.ui("common.new_project"),
                Some(Icon::Plus),
                Tone::Active,
                if s.compact { 29. } else { 33. },
            )
            .px(px(11.))
            .text_size(px(13.))
        };
        let button = button.aria_label(c.language.message(
            "templates.new_from",
            Values::new().var("name", entry.info.display_name.to_string()),
        ));
        if !entry.usable() {
            return button.opacity(0.45).unavailable(c.language);
        }
        button.on_click(cx.listener(move |v, _, _, cx| {
            let screen = v.packages.as_ref().unwrap();
            if screen.template_busy() {
                return;
            }
            if let Some(info) = screen.creation_load_state().data() {
                v.start_template_project(
                    info.clone(),
                    screen.templates_state().clone(),
                    Some(id.clone()),
                    cx,
                );
            }
        }))
    }

    pub(super) fn starter_card(
        &self,
        e: &Entry,
        star: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let small = s.inner <= 540.;
        let tight = s.inner <= 790.;
        let gap = if tight { 9. } else { 14. };
        let width = if small {
            s.inner
        } else {
            (s.inner - 2. * gap) / 3.
        };
        let height = if small {
            74.
        } else if s.compact {
            95.
        } else {
            (s.inner * 0.12).clamp(110., 150.)
        };
        let open = self.library.templates.expanded.as_ref() == Some(&e.info.id);
        let id = e.info.id.clone();
        let n = e.info.unity_versions.len();
        let subtitle = if n == 0 {
            c.language.ui("templates.add_a_unity_editor").into()
        } else {
            c.language.quantity("templates.version_count", n)
        };
        let shade = |angle, a, b, end| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(12.))
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(rgba(a), 0.),
                    linear_color_stop(rgba(b), end),
                ))
        };
        let text = column()
            .absolute()
            .inset_0()
            .pr(px(46.))
            .text_color(rgb(0xffffff))
            .when(small, |d| d.justify_center().pl(px(48.)))
            .when(!small, |d| {
                d.justify_end()
                    .pl(px(if tight {
                        12.
                    } else if s.compact {
                        14.
                    } else {
                        19.
                    }))
                    .pb(px(if tight {
                        12.
                    } else if s.compact {
                        11.
                    } else {
                        15.
                    }))
            })
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if tight || s.compact { 15. } else { 17. }))
                    .child(e.info.display_name.clone()),
            )
            .child(
                line()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .text_color(rgb(0xf2f3fa))
                    .child(div().truncate().child(subtitle))
                    .child(mark(
                        if open {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                        14.,
                        rgb(0xf2f3fa),
                    )),
            );
        let summary = div()
            .id("template-summary")
            .control(e.info.display_name.clone(), c)
            .aria_expanded(open)
            .relative()
            .size_full()
            .rounded(px(12.))
            .overflow_hidden()
            .cursor_pointer()
            .child(picture(e.kind, !self.library.prefs.hide_covers, small))
            .when(!small, |d| {
                d.child(shade(0., 0x090f1bcf, 0x090f1b00, 0.90))
                    .child(shade(70., 0x090f1b88, 0x090f1b00, 0.70))
            })
            .when(small, |d| d.child(shade(90., 0x10131ddb, 0x10131d48, 1.)))
            .child(text)
            .group("starter")
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgba(0xffffff16))
                    .when(open, |d| d.border_2().border_color(c.accent))
                    .group_hover("starter", move |d| d.border_2().border_color(c.accent)),
            )
            .on_click(cx.listener(move |v, _, _, cx| v.toggle_template(&id, cx)));
        div()
            .id(SharedString::from(e.info.id.clone()))
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .child(summary)
            .child(
                self.template_star(e, star, c, cx)
                    .absolute()
                    .left(px(if s.inner <= 680. { 8. } else { 12. }))
                    .top(px(if small { 22. } else { 10. })),
            )
            .child(
                self.use_template(e, true, c, s, cx)
                    .absolute()
                    .when(s.inner <= 680., |d| {
                        d.top(px(if small { 22. } else { 9. })).right(px(8.))
                    })
                    .when(s.inner > 680., |d| d.right(px(12.)).bottom(px(15.))),
            )
    }

    pub(super) fn template_row(
        &self,
        e: &Entry,
        edges: (bool, bool),
        star: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (first, last) = edges;
        let id = e.info.id.clone();
        let menu = id.clone();
        let right = id.clone();
        let open = self.library.templates.expanded.as_ref() == Some(&id);
        let small = s.inner <= 540.;
        let tight = s.inner <= 790.;
        let gap = if tight { 6. } else { 12. };
        let unity = match e.info.unity_versions.as_slice() {
            [only] => only.clone(),
            _ => e
                .definition
                .as_ref()
                .and_then(|t| t.unity_version.as_ref())
                .map(ToString::to_string)
                .filter(|v| v != "*")
                .unwrap_or_else(|| c.language.ui("templates.any_supported_version").into()),
        };
        let ink = if e.error.is_some() {
            c.warning
        } else if open {
            c.accent
        } else {
            c.sub
        };
        let total = line()
            .gap(px(7.))
            .flex_shrink_0()
            .text_color(ink)
            .text_size(px(if tight { 12. } else { 13. }))
            .mr(px(if tight { 6. } else { 10. }))
            .when(e.error.is_some(), |d| {
                d.child(mark(Icon::CircleAlert, 15., ink))
            })
            .child(if e.error.is_some() {
                c.language.ui("templates.check_setup").into()
            } else {
                e.contents.count(c.language)
            })
            .child(mark(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                15.,
                ink,
            ));
        let labels = column()
            .flex_1()
            .gap(px(if s.compact { 0. } else { 2. }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .text_size(px(if tight || s.compact { 14. } else { 15. }))
                    .group_hover("summary", move |d| d.text_color(c.accent))
                    .child(e.info.display_name.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_color(c.sub)
                    .text_size(px(if tight {
                        11.5
                    } else if s.compact {
                        12.
                    } else {
                        13.
                    }))
                    .child(format!("{} · Unity {unity}", e.base_name)),
            );
        let text = if small {
            labels.child(total)
        } else {
            line().gap(px(9.)).flex_1().child(labels).child(total)
        };
        let summary = line()
            .id("template-summary")
            .debug_selector(|| format!("template-summary-{id}"))
            .control(e.info.display_name.clone(), c)
            .aria_expanded(open)
            .group("summary")
            .cursor_pointer()
            .flex_1()
            .gap(px(if tight { 9. } else { 13. }))
            .py(px(if s.compact { 7. } else { 10. }))
            .min_h(px(if s.compact { 58. } else { 75. }))
            .child(symbol(e.kind, c, small))
            .child(text)
            .on_click(cx.listener(move |v, _, _, cx| v.toggle_template(&id, cx)));
        let row = line()
            .id("template-row")
            .gap(px(gap))
            .pl(px(if tight { 8. } else { 14. }))
            .pr(px(if tight { 6. } else { 10. }))
            .when(first, |d| d.rounded_t(px(INNER_RADIUS)))
            .when(last && !open, |d| d.rounded_b(px(INNER_RADIUS)))
            .hover(move |d| d.bg(c.hover.opacity(0.4)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, event: &gpui::MouseDownEvent, w, cx| {
                    v.row_menu(&right, event.position, w, cx)
                }),
            )
            .when(e.category() == Category::Vcc, |d| {
                d.child(line().w(px(28.)).justify_center().child(mark(
                    Icon::LockKeyhole,
                    15.,
                    c.dim,
                )))
            })
            .when(e.category() != Category::Vcc, |d| {
                d.child(self.template_star(e, star, c, cx))
            })
            .child(summary)
            .when(s.inner > 680., |d| {
                d.child(self.use_template(e, false, c, s, cx))
            })
            .child(
                c.button(
                    "template-actions",
                    "",
                    Some(Icon::Ellipsis),
                    Tone::Bare,
                    s.control,
                )
                .aria_label(c.language.ui("templates.template_actions"))
                .debug_selector(|| format!("template-actions-{menu}"))
                .on_click(cx.listener(
                    move |v, event: &gpui::ClickEvent, w, cx| {
                        v.row_menu(&menu, event.position(), w, cx)
                    },
                )),
            );
        column()
            .id(SharedString::from(e.info.id.clone()))
            .flex_shrink_0()
            .when(!first, |d| d.border_t_1().border_color(c.border))
            .when(first, |d| d.rounded_t(px(INNER_RADIUS)))
            .when(last, |d| d.rounded_b(px(INNER_RADIUS)))
            .child(row)
            .when(open, |d| {
                d.bg(c.accent.opacity(0.05))
                    .anchor_scroll(self.library.templates.reveal.clone())
                    .child(
                        self.template_details(e, c, s, cx)
                            .border_t_1()
                            .border_color(c.tint)
                            .ml(px(if small {
                                10.
                            } else if tight {
                                14.
                            } else {
                                54.
                            }))
                            .mr(px(if small {
                                10.
                            } else if tight {
                                14.
                            } else {
                                20.
                            })),
                    )
                    .child(stripe(c, edges))
            })
    }

    pub(super) fn template_details(
        &self,
        e: &Entry,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = e.info.id.clone();
        let custom = e.category() == Category::Alcom;
        let meta = line()
            .flex_wrap()
            .gap(px(7.))
            .text_color(c.sub)
            .text_size(px(12.5))
            .py(px(if s.compact { 5. } else { 10. }));
        let meta = if template_display_id(&id).is_some() {
            meta.child(c.language.ui("templates.template_id"))
                .child(mono(id.clone(), c).text_color(c.text))
                .child(
                    c.button("copy-template-id", "", Some(Icon::Copy), Tone::Bare, 26.)
                        .aria_label(c.language.ui("templates.copy_template_id"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.clone()));
                            v.push_toast(
                                ToastKind::Success,
                                c.language.ui("templates.template_id_copied"),
                                cx,
                            );
                        })),
                )
        } else if e.category() == Category::Vcc {
            meta.child(mark(Icon::FolderOpen, 16., c.sub))
                .child(e.info.source_path.clone().unwrap_or_default())
        } else {
            meta.child(c.language.ui("templates.no_public_template_id"))
        };
        let meta = meta.when(custom, |d| {
            d.child(div().when(s.inner > 680., |d| d.ml_auto()).child(
                if let Some(updated) = e.info.update_date.as_deref() {
                    c.language.message(
                        "templates.updated",
                        Values::new().var("date", date(Some(updated), c.language)),
                    )
                } else {
                    c.language.ui("templates.unknown_date").into()
                },
            ))
        });
        let edit = e.info.id.clone();
        let footer = line()
            .flex_wrap()
            .gap(px(9.))
            .py(px(if s.compact { 5. } else { 8. }))
            .text_size(px(12.))
            .text_color(c.sub)
            .when(e.info.unity_versions.len() > 1, |d| {
                d.child(format!("Unity {}", e.info.unity_versions.join(" · ")))
            })
            .when(e.info.has_unitypackage, |d| {
                d.child(
                    line()
                        .gap(px(6.))
                        .text_color(c.warning)
                        .child(mark(Icon::Info, 14., c.warning))
                        .child(c.language.ui("templates.local_files_block_export")),
                )
            })
            .when(s.inner > 680., |d| d.child(div().flex_1()))
            .when(custom, |d| {
                d.child(
                    c.button(
                        "edit-template",
                        c.language.ui("templates.edit_template"),
                        Some(Icon::Pencil),
                        Tone::Bare,
                        29.,
                    )
                    .px(px(7.))
                    .text_size(px(12.5))
                    .on_click(
                        cx.listener(move |v, _, _, cx| v.edit_template(Some(&edit), false, cx)),
                    ),
                )
            })
            .when(s.inner <= 680. || e.category() == Category::Builtin, |d| {
                d.child(self.use_template(e, false, c, s, cx))
            });
        let catalog = self.library.templates.catalog.as_ref().unwrap();
        let warning = e.error.clone().or_else(|| {
            e.definition
                .as_ref()?
                .vpm_dependencies
                .iter()
                .find_map(|(id, range)| catalog.requirement_warning(id, range))
        });
        column()
            .child(meta)
            .when_some(warning, |d, msg| {
                d.child(note(msg, c).text_color(c.warning).mb(px(12.)))
            })
            .child(contents(&e.contents, c, s.compact, s.inner <= 540.))
            .child(footer)
    }
}

pub(super) fn contents(data: &Contents, c: Palette, compact: bool, narrow: bool) -> Div {
    if data.empty() {
        return note(
            c.language
                .ui("templates.starts_with_an_empty_unity_project"),
            c,
        );
    }
    let mut list = panel(c).rounded(px(9.)).bg(c.field);
    let row = |glyph: Div,
               name: String,
               source: String,
               version: String,
               file: bool,
               warning: bool,
               index: usize| {
        let title = div()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c.text)
            .child(name);
        let source = div()
            .truncate()
            .text_size(px(if narrow { 11.5 } else { 12. }))
            .child(source);
        let labels = if narrow {
            column().flex_1().child(title).child(source)
        } else {
            line()
                .flex_1()
                .gap(px(10.))
                .child(title.flex_1())
                .child(source.w(gpui::relative(0.43)))
        };
        let end = if file {
            note(version, c).when(warning, |d| d.text_color(c.warning))
        } else {
            mono(version, c)
                .rounded(px(5.))
                .bg(c.soft)
                .px(px(7.))
                .py(px(2.))
        };
        line()
            .gap(px(10.))
            .flex_shrink_0()
            .px(px(if narrow { 11. } else { 14. }))
            .py(px(if compact { 5. } else { 8. }))
            .text_size(px(13.))
            .text_color(c.sub)
            .when(index > 0, |d| d.border_t_1().border_color(c.border))
            .child(glyph.size(px(27.)).rounded(px(7.)))
            .child(labels)
            .child(
                line()
                    .justify_end()
                    .when(narrow, |d| d.max_w(px(106.)))
                    .when(!narrow, |d| d.w(gpui::relative(0.16)))
                    .child(end),
            )
    };
    for (i, p) in data.packages.iter().enumerate() {
        list = list.child(row(
            style::package_glyph(&p.id, c, true),
            p.name.clone(),
            p.source.clone(),
            p.version.clone(),
            false,
            false,
            i,
        ));
    }
    for (i, path) in data.files.iter().enumerate() {
        let missing = data.missing.contains(path);
        list = list.child(row(
            line()
                .justify_center()
                .bg(c.warning.opacity(0.12))
                .child(mark(Icon::Archive, 16., c.warning)),
            file_name(path),
            c.language.ui("templates.unity_package").into(),
            if missing {
                c.language.ui("templates.missing")
            } else {
                c.language.ui("templates.local_file")
            }
            .into(),
            true,
            missing,
            i + data.packages.len(),
        ));
    }
    list
}
