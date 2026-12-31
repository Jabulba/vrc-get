// SPDX-License-Identifier: MPL-2.0

//! Native repository workspace. The parent owns the environment and handles
//! picker effects. Rows refer to a source by ID, including during a drag.

mod dialogs;
mod menu;
#[cfg(test)]
pub(super) mod tests;

use super::*;
use crate::packages::{
    ImportDialog, TabLoad,
    repositories::{CURATED_REPO_ID, OFFICIAL_REPO_ID},
    sources::{Filter as SourceFilter, Source},
    user_packages::version_string,
};
use alcom_core::{dto::TauriBasePackageInfo, operations::packages::TauriDownloadRepository};
use gpui::{MouseButton, rgb};
use style::{Tone, mark};

use resources::{column, line};

fn source_icon(id: &str, name: &str, c: Palette, size: f32) -> Div {
    let lower = name.to_lowercase();
    let (icon, color) = match id {
        OFFICIAL_REPO_ID => (Icon::BadgeCheck, 0x94b7ff),
        CURATED_REPO_ID => (Icon::Gem, 0xc5a5ff),
        _ if ["shader", "toon", "material", "texture"]
            .iter()
            .any(|s| lower.contains(s)) =>
        {
            (Icon::Palette, 0xf58899)
        }
        _ if lower.contains("tool") => (Icon::Wrench, 0x46d7c8),
        _ if lower.contains("avatar") => (Icon::UserRound, 0xc5a5ff),
        _ if lower.contains("world") => (Icon::Globe, 0x94b7ff),
        _ if lower.contains("creator") => (Icon::Sparkles, 0xefbd79),
        _ => (Icon::Boxes, 0xefbd79),
    };
    let ink = if c.base.r < 0.5 {
        rgb(color)
    } else {
        rgb(0x000000).blend(rgb(color).opacity(0.58))
    };
    line()
        .justify_center()
        .flex_shrink_0()
        .rounded(px(11.))
        .size(px(size))
        .bg(ink.opacity(0.12))
        .child(mark(icon, size * 0.5, ink))
}

fn package_count(n: usize, lang: Language) -> String {
    lang.quantity("packages.count", n)
}

enum PackageLayout {
    Inline {
        size: Size,
        id: String,
        url: Option<String>,
    },
    Review,
}

impl PackageLayout {
    fn packages<'a>(&self, screen: &'a PackagesScreen) -> Option<&'a [TauriBasePackageInfo]> {
        match self {
            Self::Inline { id, url, .. } => screen.sources.catalog.packages_for(id, url.as_deref()),
            Self::Review => match screen.dialog()? {
                PackagesDialog::AddRepository(AddRepositoryDialog::Confirming { info, .. }) => {
                    Some(&info.packages)
                }
                PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                    pairs,
                    open: Some(i),
                }) => match &pairs.get(*i)?.1 {
                    TauriDownloadRepository::Success { value } => Some(&value.packages),
                    _ => None,
                },
                _ => None,
            },
        }
    }
}

fn package_list(
    count: usize,
    c: Palette,
    layout: PackageLayout,
    cx: &Context<ProjectsView>,
) -> Div {
    let (compact, stack) = match &layout {
        PackageLayout::Inline { size, .. } => (size.compact, size.inner < 565.),
        PackageLayout::Review => (false, true),
    };
    let list = column()
        .flex_shrink_0()
        .bg(c.field)
        .rounded(px(9.))
        .border_1()
        .border_color(c.border)
        .overflow_hidden();
    if count == 0 {
        return list.child(
            div()
                .p(px(13.))
                .text_color(c.sub)
                .child(c.language.ui("repositories.no_packages_in_this_repository")),
        );
    }
    // The parent scrolls the entire page or dialog. Reserve the full list height
    // here, and lay out just the rows inside its clip once the offset is known.
    // Only regular desktop rows have a shorter first row (no separator).
    let (row_height, first_row_adjustment) = match (stack, compact) {
        (true, _) => (56., 0.),
        (false, true) => (40., 0.),
        (false, false) => (49., 1.),
    };
    let offset = move |i: usize| px((i as f32 * row_height - first_row_adjustment).max(0.));
    let view = cx.entity();
    list.child(
        gpui::canvas(
            move |bounds, window, cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                if visible.is_empty() {
                    return None;
                }
                let packages = layout.packages(view.read(cx).packages.as_ref()?)?;
                let row_at = |y| (f32::from(y - bounds.top()) + first_row_adjustment) / row_height;
                let start = row_at(visible.top()).floor() as usize;
                let end = row_at(visible.bottom()).ceil() as usize;
                let mut rows = column().w(bounds.size.width);
                for (i, pkg) in packages.iter().enumerate().take(end).skip(start) {
                    rows = rows.child(package_row(
                        pkg,
                        i,
                        offset(i + 1) - offset(i),
                        stack,
                        &layout,
                        c,
                    ));
                }
                let mut rows = rows.into_any_element();
                rows.prepaint_as_root(
                    bounds.origin + gpui::point(px(0.), offset(start)),
                    bounds.size.map(gpui::AvailableSpace::Definite),
                    window,
                    cx,
                );
                Some(rows)
            },
            |_, rows, window, cx| {
                if let Some(mut rows) = rows {
                    rows.paint(window, cx);
                }
            },
        )
        .flex_shrink_0()
        .h(offset(count)),
    )
}

fn package_row(
    pkg: &TauriBasePackageInfo,
    i: usize,
    height: gpui::Pixels,
    stack: bool,
    layout: &PackageLayout,
    c: Palette,
) -> Div {
    let title = pkg
        .display_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&pkg.name);
    let caption = div()
        .truncate()
        .min_w_0()
        .text_size(px(13.5))
        .text_color(c.text)
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.to_owned());
    let id = div()
        .truncate()
        .min_w_0()
        .text_size(px(12.5))
        .text_color(c.sub)
        .child(pkg.name.clone());
    line()
        .debug_selector(|| format!("source-package-{i}"))
        .flex_shrink_0()
        .gap(px(if stack { 9. } else { 12. }))
        .px(px(if stack { 10. } else { 14. }))
        .h(height)
        .when(i > 0, |d| d.border_t_1().border_color(c.border))
        .child(match layout {
            PackageLayout::Inline { .. } => style::package_glyph(&pkg.name, c, true),
            PackageLayout::Review => line()
                .size(px(28.))
                .justify_center()
                .flex_shrink_0()
                .rounded(px(8.))
                .bg(c.warning.opacity(0.12))
                .child(mark(Icon::Package, 16., c.warning)),
        })
        .child(if stack {
            column().flex_1().child(caption).child(id)
        } else {
            line().flex_1().child(caption.flex_1()).child(id.flex_1())
        })
        .child(
            div()
                .max_w(px(135.))
                .truncate()
                .rounded(px(5.))
                .px(px(7.))
                .py(px(2.))
                .bg(c.soft)
                .text_color(c.sub)
                .font_family("monospace")
                .text_size(px(11.5))
                .child(version_string(&pkg.version)),
        )
}

impl ProjectsView {
    pub(in crate::projects_view) fn repository_body(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = self.packages.as_mut().unwrap();
        screen.poll_sources();
        screen.prepare_grips(cx);
        let screen = self.packages.as_ref().unwrap();
        let groups = screen.groups();
        let body = column()
            .flex_1()
            .min_h_0()
            .text_color(c.text)
            .child(self.repository_header(c, s, cx))
            .child(self.resource_toolbar(groups.counts, c, s, window, cx));
        let mut scroll = column()
            .id("repository-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_controls(&screen.sources.scroll)
            .pb(px(s.pad));
        if !groups.builtin.is_empty() {
            scroll = scroll.child(self.repository_group(
                c.language.ui("common.built_in"),
                &groups.builtin,
                c,
                s,
                cx,
            ));
        }
        if !groups.custom.is_empty() {
            scroll = scroll.child(self.repository_group(
                c.language.ui("common.custom"),
                &groups.custom,
                c,
                s,
                cx,
            ));
        }
        if groups.custom.is_empty()
            && (groups.builtin.is_empty()
                || (screen.search().is_empty() && screen.sources.filter == SourceFilter::All))
        {
            #[derive(Clone, Copy)]
            enum EmptyAction {
                Retry,
                Clear,
                Add,
            }
            let (message, action) = match screen.repos_load_state() {
                TabLoad::Failed(err) => (err.clone(), Some(EmptyAction::Retry)),
                TabLoad::NotLoaded | TabLoad::Loading => (
                    c.language.ui("repositories.loading_repositories").into(),
                    None,
                ),
                _ if !screen.search().is_empty() || screen.sources.filter != SourceFilter::All => (
                    c.language
                        .ui("repositories.no_matching_repositories")
                        .into(),
                    Some(EmptyAction::Clear),
                ),
                _ => (
                    c.language
                        .ui("repositories.no_custom_repositories_yet")
                        .into(),
                    Some(EmptyAction::Add),
                ),
            };
            scroll = scroll.child(
                column()
                    .mt(px(26.))
                    .gap(px(12.))
                    .items_center()
                    .border_1()
                    .border_color(c.border)
                    .rounded(px(12.))
                    .p(px(28.))
                    .text_color(c.sub)
                    .child(mark(Icon::Boxes, 24., c.sub))
                    .child(message)
                    .when_some(action, |d, action| {
                        let label = c.language.ui(match action {
                            EmptyAction::Retry => "common.retry",
                            EmptyAction::Clear => "common.clear_filters",
                            EmptyAction::Add => "common.add_repository",
                        });
                        d.child(
                            c.button("empty-repository", label, None, Tone::Solid, s.control)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let screen = this.packages.as_mut().unwrap();
                                    match action {
                                        EmptyAction::Retry => screen.load_repositories(),
                                        EmptyAction::Clear => {
                                            screen.sources.filter = SourceFilter::All;
                                            screen.set_search(String::new());
                                        }
                                        EmptyAction::Add => screen.open_add_dialog(),
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
        // The new row first exists after the settings reload. Its anchor is
        // measured during layout, then applied to the next frame.
        if !screen.repository_busy() && !screen.catalog_loading() && screen.sources.reveal.is_some()
        {
            let visible = screen
                .sources
                .expanded
                .as_deref()
                .is_some_and(|id| groups.find(id).is_some());
            let anchor = self.packages.as_mut().unwrap().sources.reveal.take();
            if let Some(anchor) = anchor
                && visible
            {
                anchor.scroll_to(window, cx);
                window.request_animation_frame();
            }
        }
        body.child(scroll)
    }

    fn repository_header(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let stacked = s.inner < 585.;
        let narrow = s.pad <= 15. || s.inner < 700.;
        let screen = self.packages.as_ref().unwrap();
        let busy = screen.repository_busy();
        let export = !screen.catalog_loading()
            && screen
                .repos_load_state()
                .data()
                .is_some_and(|info| info.user_repositories.iter().any(|r| r.url.is_some()));
        let title = div()
            .truncate()
            .text_size(px(if narrow {
                25.
            } else if s.compact {
                26.
            } else {
                30.
            }))
            .line_height(px(if narrow { 30. } else { s.control }))
            .font_weight(FontWeight::BOLD)
            .child(c.language.ui("common.repositories"));
        let actions = line()
            .flex_wrap()
            .gap(px(if stacked { 7. } else { 10. }))
            .when(stacked, |d| d.w_full())
            .children(
                [
                    (Icon::FileDown, c.language.ui("common.import")),
                    (Icon::FileUp, c.language.ui("common.export")),
                    (Icon::Plus, c.language.ui("common.add_repository")),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (icon, title))| {
                    let enabled = !busy && (i != 1 || export);
                    c.button(
                        ("source-action", i),
                        title,
                        Some(icon),
                        if i == 2 { Tone::Primary } else { Tone::Solid },
                        s.control,
                    )
                    .when(narrow, |b| b.px(px(10.)).gap(px(6.)).text_size(px(13.)))
                    .when(stacked, |b| b.flex_grow(1.))
                    .when(!enabled, |b| b.opacity(0.48).unavailable(c.language))
                    .when(enabled, |b| {
                        b.on_click(cx.listener(move |this, _, _, cx| {
                            this.library.query_selected = false;
                            let screen = this.packages.as_mut().unwrap();
                            screen.clear_review();
                            match i {
                                0 => screen.enter_list(String::new()),
                                1 => screen.sources.export = true,
                                _ => screen.open_add_dialog(),
                            }
                            cx.notify();
                        }))
                    })
                }),
            );
        let head = if stacked {
            column().gap(px(13.))
        } else {
            line()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .min_h(px(s.control))
        };
        head.flex_shrink_0()
            .mb(px(if narrow {
                16.
            } else if s.compact {
                19.
            } else {
                24.
            }))
            .child(title)
            .child(actions)
    }
    fn repository_group(
        &self,
        title: &'static str,
        rows: &[Source<'_>],
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let compact = s.compact;
        let hint = rows.len() > 1 && rows[0].position.is_some();
        let loading = self.packages.as_ref().unwrap().catalog_loading();
        let header = line()
            .flex_wrap()
            .gap_x(px(10.))
            .gap_y(px(5.))
            .min_h(px(if compact { 21. } else { 24. }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if compact { 17. } else { 19. }))
                    .child(title),
            )
            .child(
                div()
                    .px(px(7.))
                    .rounded(px(7.))
                    .bg(c.soft)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.sub)
                    .child(rows.len().to_string()),
            )
            .when(loading, |d| d.child(mark(Icon::RefreshCw, 14., c.sub)))
            .when(hint, |d| {
                d.child(
                    line()
                        .ml_auto()
                        .gap(px(5.))
                        .text_size(px(12.5))
                        .text_color(c.sub)
                        .child(mark(Icon::GripVertical, 13., c.sub))
                        .child(c.language.ui("repositories.drag_to_reorder")),
                )
            });
        let card = column()
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .bg(c.card)
            .overflow_hidden()
            .flex_shrink_0()
            .children(
                rows.iter()
                    .enumerate()
                    .map(|(i, row)| self.source_row(*row, i != 0, i + 1 == rows.len(), c, s, cx)),
            );
        column()
            .flex_shrink_0()
            .mt(px(if compact { 18. } else { 27. }))
            .gap(px(if compact { 8. } else { 13. }))
            .child(header)
            .child(card)
    }

    fn source_row(
        &self,
        row: Source<'_>,
        border: bool,
        last: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = self.packages.as_ref().unwrap();
        let open = screen.sources.expanded.as_deref() == Some(row.id);
        let mobile = s.inner < 565.;
        let small = s.inner < 770. || s.compact;
        let pad = if mobile {
            10.
        } else if small {
            13.
        } else {
            17.
        };
        let gap = if mobile {
            8.
        } else if small {
            10.
        } else {
            14.
        };
        let icon_size = if mobile {
            31.
        } else if s.compact {
            33.
        } else if small {
            36.
        } else {
            42.
        };
        let custom = row.position.is_some();
        let ink = if open { c.accent } else { c.sub };
        let count = row
            .packages
            .map(|p| package_count(p.len(), c.language))
            .unwrap_or_else(|| {
                if screen.catalog_loading() {
                    c.language.ui("common.loading").into()
                } else {
                    c.language.ui("repositories.uncached").into()
                }
            });
        let caption = line()
            .gap(px(7.))
            .text_size(px(if mobile { 12.5 } else { 13.5 }))
            .text_color(ink)
            .font_weight(FontWeight::MEDIUM)
            .flex_shrink_0()
            .when(s.inner >= 770., |d| {
                d.mr(px(14.)).child(mark(Icon::Package, 15., ink))
            })
            .child(count)
            .child(mark(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                15.,
                ink,
            ));
        let name = column()
            .flex_1()
            .gap(px(1.))
            .child(
                div()
                    .text_size(px(if small { 14.5 } else { 15.5 }))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if open { c.accent } else { c.text })
                    .child(row.name.to_owned()),
            )
            .child(
                div()
                    .text_size(px(if mobile {
                        11.5
                    } else if small {
                        12.
                    } else {
                        13.
                    }))
                    .truncate()
                    .text_color(c.sub)
                    .child(row.url.unwrap_or(row.id).to_owned()),
            );
        let content = if mobile {
            line().flex_1().child(name.child(caption))
        } else {
            line().flex_1().gap(px(gap)).child(name).child(caption)
        };
        let expand_id = row.id.to_owned();
        let main = line()
            .id(SharedString::from(format!("expand-{}", row.id)))
            .control(row.name.to_owned(), c)
            .aria_expanded(open)
            .cursor_pointer()
            .h_full()
            .flex_1()
            .gap(px(gap))
            .when(!row.visible, |d| d.opacity(0.70))
            .child(source_icon(row.id, row.name, c, icon_size))
            .child(content)
            .on_click(cx.listener(move |this, _, _, cx| {
                let state = &mut this.packages.as_mut().unwrap().sources;
                state.expanded = (!open).then(|| expand_id.clone());
                cx.notify();
            }));
        let visible = row.visible;
        let id = row.id.to_owned();
        let toggle = line()
            .id(SharedString::from(format!("visibility-{id}")))
            .control(
                c.language.message(
                    "repositories.show_named",
                    Values::new().var("name", row.name.to_string()),
                ),
                c,
            )
            .role(gpui::Role::Switch)
            .aria_toggled(visible.into())
            .when(screen.repository_busy(), |d| d.unavailable(c.language))
            .cursor_pointer()
            .gap(px(12.))
            .flex_shrink_0()
            .h_full()
            .when(s.inner >= 770., |d| {
                d.child(
                    div()
                        .border_l_1()
                        .border_color(c.border)
                        .pl(px(21.))
                        .text_size(px(13.5))
                        .text_color(c.sub)
                        .child(if visible {
                            c.language.ui("repositories.visible")
                        } else {
                            c.language.ui("repositories.hidden")
                        }),
                )
            })
            .child(resources::switch(c, visible))
            .when(!screen.repository_busy(), |b| {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    let screen = this.packages.as_mut().unwrap();
                    if !screen.repository_busy() {
                        screen.toggle_visibility(id.clone(), !visible);
                        cx.notify();
                    }
                }))
            });
        let menu_id = row.id.to_owned();
        let right_id = menu_id.clone();
        let drag_id = menu_id.clone();
        let row_height = if mobile {
            if s.compact { 71. } else { 84. }
        } else if s.compact {
            60.
        } else {
            82.
        };
        let bar = line()
            .id(SharedString::from(format!("source-{}", row.id)))
            .when(open, |d| d.anchor_scroll(screen.sources.reveal.clone()))
            .pl(px(pad))
            .pr(px(if mobile { 6. } else { 11. }))
            .h(px(row_height))
            .gap(px(gap))
            .flex_shrink_0()
            .when(!border, |d| d.rounded_t(px(11.)))
            .when(last && !open, |d| d.rounded_b(px(11.)))
            .when(open, |d| d.bg(c.soft))
            .hover(move |d| d.bg(c.hover))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    this.open_source_menu(&right_id, e.position, false, window, cx);
                }),
            )
            .when(custom, |d| {
                d.drag_over::<menu::DragSource>(move |d, _, _, _| d.bg(c.tint))
                    .on_drop(cx.listener(move |this, drag: &menu::DragSource, _, cx| {
                        this.packages
                            .as_mut()
                            .unwrap()
                            .move_source(&drag.id, &drag_id);
                        cx.notify();
                    }))
            })
            .child(if custom {
                self.source_grip(row, c, cx).into_any_element()
            } else {
                line()
                    .flex_shrink_0()
                    .w(px(19.))
                    .justify_center()
                    .child(mark(Icon::LockKeyhole, 15., c.dim))
                    .into_any_element()
            })
            .child(main)
            .child(toggle)
            .child(
                c.button(
                    SharedString::from(format!("actions-{menu_id}")),
                    "",
                    Some(Icon::Ellipsis),
                    Tone::Bare,
                    s.control,
                )
                .aria_label(c.language.message(
                    "repositories.actions_for",
                    Values::new().var("name", row.name.to_string()),
                ))
                .on_click(cx.listener(
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        this.open_source_menu(&menu_id, event.position(), false, window, cx);
                    },
                )),
            );
        column()
            .flex_shrink_0()
            .when(border, |d| d.border_t_1().border_color(c.border))
            .when(!border, |d| d.rounded_t(px(11.)))
            .when(last, |d| d.rounded_b(px(11.)))
            .when(open, |d| d.bg(c.accent.opacity(0.05)))
            .child(bar)
            .when(open, |d| {
                d.child(self.repository_details(
                    row,
                    c,
                    s,
                    if mobile { pad } else { pad + 19. + gap },
                    cx,
                ))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(if border { 0. } else { 5. }))
                        .bottom(px(if last { 5. } else { 0. }))
                        .w(px(3.))
                        .bg(c.accent),
                )
            })
    }

    fn repository_details(
        &self,
        row: Source<'_>,
        c: Palette,
        s: Size,
        inset: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = row.id.to_owned();
        let headers = row.headers.len();
        let mut details = column()
            .ml(px(inset))
            .mr(px(if s.inner < 565. { 10. } else { 21. }))
            .pb(px(14.))
            .border_t_1()
            .border_color(c.accent.opacity(0.24))
            .child(
                line()
                    .h(px(if s.compact { 40. } else { 48. }))
                    .gap(px(7.))
                    .text_color(c.sub)
                    .text_size(px(13.))
                    .child(c.language.ui("repositories.repository_id"))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family("monospace")
                            .text_color(c.text)
                            .text_size(px(12.))
                            .child(id.clone()),
                    )
                    .child(
                        c.button(
                            SharedString::from(format!("copy-id-{id}")),
                            "",
                            Some(Icon::Copy),
                            Tone::Bare,
                            25.,
                        )
                        .aria_label(c.language.ui("repositories.copy_repository_id"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_source(
                                id.clone(),
                                c.language.ui("repositories.repository_id_copied"),
                                cx,
                            )
                        })),
                    )
                    .when(headers > 0, |d| {
                        d.child(
                            line()
                                .ml_auto()
                                .gap(px(5.))
                                .child(mark(Icon::KeyRound, 14., c.sub))
                                .child(c.language.quantity("repositories.header_count", headers)),
                        )
                    }),
            );
        if let Some(packages) = row.packages {
            details = details.child(package_list(
                packages.len(),
                c,
                PackageLayout::Inline {
                    size: s,
                    id: row.id.to_owned(),
                    url: row.url.map(str::to_owned),
                },
                cx,
            ));
        } else {
            let screen = self.packages.as_ref().unwrap();
            details = details.child(
                line()
                    .text_size(px(13.))
                    .text_color(c.sub)
                    .gap(px(10.))
                    .child(if screen.catalog_loading() {
                        c.language.ui("repositories.reading_packages")
                    } else {
                        c.language.ui("repositories.no_cached_package_list")
                    })
                    .when(!screen.catalog_loading(), |d| {
                        d.child(
                            c.button(
                                "refresh-source-cache",
                                c.language.ui("common.refresh"),
                                Some(Icon::RefreshCw),
                                Tone::Solid,
                                s.control,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.packages.as_mut().unwrap().refresh_sources();
                                cx.notify();
                            })),
                        )
                    }),
            );
        }
        details
    }
}
