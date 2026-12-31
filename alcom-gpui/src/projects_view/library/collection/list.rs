// SPDX-License-Identifier: MPL-2.0

use super::*;

struct Table {
    pad: f32,
    gap: f32,
    star: f32,
    columns: Vec<(SortingKey, f32)>,
    actions: f32,
}

fn radius(s: Size) -> f32 {
    if s.compact { 8. } else { 12. }
}

impl Table {
    fn new(width: f32) -> Self {
        let roomy = width >= 980.;
        let star = if roomy { 30. } else { 26. };
        let pad = if width < 581. {
            6.
        } else if width < 836. {
            10.
        } else {
            14.
        };
        let gap = if roomy { 12. } else { 9. };
        let actions = if roomy {
            270.
        } else if width >= 705. {
            247.
        } else if width >= 581. {
            210.
        } else {
            144.
        };
        let unit = ((width - 2. - pad * 2. - star - gap * 6. - actions) / 6.6).max(0.);
        let columns = [
            (SortingKey::Type, 836., 80.),
            (SortingKey::Unity, 581., 97.),
            (SortingKey::CreatedAt, 980., 85.),
            (SortingKey::LastModified, 705., 106.),
        ]
        .into_iter()
        .filter(|(_, min, _)| width >= *min)
        .map(|(k, _, base): (SortingKey, f32, f32)| (k, base.max(unit)))
        .collect();
        Self {
            pad,
            gap,
            star,
            columns,
            actions,
        }
    }

    fn row(&self, c: Palette) -> Div {
        div()
            .w_full()
            .flex()
            .flex_shrink_0()
            .items_center()
            .px(px(self.pad))
            .gap(px(self.gap))
            .text_color(c.sub)
            .border_b_1()
            .border_color(c.border)
    }
}

impl ProjectsView {
    pub(super) fn project_list(
        &self,
        order: Rc<[usize]>,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let table = Table::new(s.inner);
        let mut heading = table
            .row(c)
            .bg(c.field)
            .rounded_t(px(radius(s) - 1.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .h(px(if s.compact { 36. } else { 42. }))
            .child(div().w(px(table.star)).flex_shrink_0());
        for (key, width) in
            std::iter::once((SortingKey::Name, 0.)).chain(table.columns.iter().copied())
        {
            let label = match key {
                SortingKey::Name => c.language.ui("common.name"),
                SortingKey::Type => c.language.ui("common.type"),
                SortingKey::Unity => "Unity",
                SortingKey::CreatedAt => c.language.ui("common.added"),
                SortingKey::LastModified => c.language.ui("common.last_modified"),
            };
            heading = heading.child(
                div()
                    .id(("sort-by", key as usize))
                    .control(
                        c.language
                            .message("library.sort_by", Values::new().var("label", label)),
                        c,
                    )
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .min_w_0()
                    .when(width > 0., |d| d.w(px(width)).flex_shrink_0())
                    .when(width == 0., |d| d.flex_1())
                    .hover(move |d| d.text_color(c.accent))
                    .child(div().truncate().child(label))
                    .when(self.sorting.key() == key, |d| {
                        d.child(mark(
                            if descending(self.sorting) {
                                Icon::ArrowDown
                            } else {
                                Icon::ArrowUp
                            },
                            14.,
                            c.sub,
                        ))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_sorting_key(key, cx))),
            );
        }
        heading = heading.child(div().w(px(table.actions)).flex_shrink_0());
        let rows = gpui::uniform_list(
            "project-list",
            order.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let projects = this.library_source();
                range
                    .map(|i| {
                        this.project_row(
                            &projects[order[i]],
                            c,
                            s,
                            &table,
                            i + 1 == order.len(),
                            cx,
                        )
                    })
                    .collect()
            }),
        )
        .with_sizing_behavior(gpui::ListSizingBehavior::Infer)
        .w_full()
        .min_h_0()
        .track_scroll(&self.library.scroll);
        div()
            .self_start()
            .w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(radius(s)))
            .border_1()
            .border_color(c.border)
            .bg(c.card)
            .child(heading)
            .child(rows)
    }

    fn project_row(
        &self,
        p: &TauriProject,
        c: Palette,
        s: Size,
        table: &Table,
        last: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.library.selected.as_deref() == Some(p.path());
        let (w, h) = if s.inner < 980. {
            (39., 34.)
        } else if s.compact {
            (40., 32.)
        } else {
            (50., 40.)
        };
        let project = self
            .inspect_button(p, "summary", c, cx)
            .flex()
            .items_center()
            .flex_1()
            .gap(px(10.))
            .when(s.inner > 380., |d| {
                d.child(self.artwork(p, h, false).w(px(w)).rounded(px(6.)))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .line_height(px(if s.compact { 16. } else { 20. }))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.text)
                            .text_size(px(if s.compact { 13.5 } else { 14.5 }))
                            .child(title(p).to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if s.compact { 11.5 } else { 12. }))
                            .text_color(c.dim)
                            .child(p.path().to_owned()),
                    ),
            );
        let mut row = table
            .row(c)
            // Keep the same text baseline when the table border replaces the divider.
            .when(last, |d| d.border_color(rgba(0)))
            .h(px(if s.compact { 44. } else { 63. }))
            .text_size(px(13.))
            .child(self.star(p, c, false, table.star, cx))
            .child(project);
        for &(key, width) in &table.columns {
            let cell = match key {
                SortingKey::Name => unreachable!(),
                SortingKey::Type => {
                    let (icon, label) = self.kind(p);
                    metadata(icon, c.sub, label)
                }
                SortingKey::Unity => match unavailable(p, c.language) {
                    None => div().child(p.unity().to_owned()),
                    Some(label) => div().text_color(c.warning).child(label),
                },
                SortingKey::CreatedAt => div().child(listing::day_string(p.created_at())),
                SortingKey::LastModified => div().child(self.modified(p)),
            };
            row = row.child(cell.w(px(width)).truncate().flex_shrink_0());
        }
        let actions = div()
            .w(px(table.actions))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .child(
                self.launch(p, c, s.control - 3., false, cx)
                    .px(px(7.))
                    .gap(px(5.))
                    .text_size(px(12.5)),
            )
            .when(s.inner >= 581., |d| {
                d.child(
                    self.manage_button(p, c, s.control - 3., false, cx)
                        .px(px(7.))
                        .text_size(px(12.5)),
                )
            })
            .when(s.inner >= 705., |d| {
                d.child(self.backup_action(p, c, 28., Tone::Bare, false, cx))
            })
            .child(self.more(p, c, cx));
        self.project_container(p, cx)
            .w_full()
            .when(last, |d| d.rounded_b(px(radius(s) - 1.)))
            .when(selected, |d| d.bg(c.wash))
            .hover(move |d| d.bg(c.hover))
            .child(row.child(actions))
    }
}
