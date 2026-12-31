// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) fn columns(width: f32) -> usize {
    if width >= 1340. {
        4
    } else if width > 795. {
        3
    } else if width > 470. {
        2
    } else {
        1
    }
}

impl ProjectsView {
    pub(super) fn gallery(
        &self,
        order: Rc<[usize]>,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let count = columns(s.inner);
        let width = (s.inner + s.gap) / count as f32 - s.gap;
        let grid = gpui::uniform_list(
            "project-gallery",
            order.len().div_ceil(count),
            cx.processor(move |this, rows: Range<usize>, _, cx| {
                let projects = this.library_source();
                rows.map(|row| {
                    let start = row * count;
                    let indices = &order[start..(start + count).min(order.len())];
                    div().flex().w_full().gap(px(s.gap)).pb(px(s.gap)).children(
                        indices
                            .iter()
                            .map(|&i| this.tile(&projects[i], c, s, width, cx)),
                    )
                })
                .collect()
            }),
        )
        .size_full()
        .pb(px(s.pad - s.gap))
        .track_scroll(&self.library.scroll);
        div().size_full().min_w_0().child(grid)
    }

    fn tile(
        &self,
        p: &TauriProject,
        c: Palette,
        s: Size,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.library.selected.as_deref() == Some(p.path());
        let tight = width < 330. || s.inner <= 1060.;
        let ratio = if s.inner <= 696. {
            1.96
        } else if s.compact {
            2.9
        } else if self.library.prefs.hide_covers {
            3.1
        } else {
            2.18
        };
        let height = width / ratio - 1.;
        let pad = if s.compact {
            12.
        } else if tight {
            13.
        } else {
            16.
        };
        let photo = div()
            .relative()
            .w_full()
            .h(px(height))
            .flex_shrink_0()
            .overflow_hidden()
            .child(
                self.inspect_button(p, "cover", c, cx)
                    .size_full()
                    .child(self.artwork(p, height, false)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left(px(12.))
                    .child(self.kind_badge(p)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(11.))
                    .right(px(11.))
                    .child(self.star(p, c, true, 30., cx)),
            );
        let name = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(28.))
            .gap(px(6.))
            .child(
                self.inspect_button(p, "name", c, cx)
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if tight { 16. } else { 17.5 }))
                    .hover(move |d| d.text_color(c.accent))
                    .child(title(p).to_owned()),
            )
            .child(self.more(p, c, cx).mr(px(-5.)));
        let version = match unavailable(p, c.language) {
            Some(problem) => metadata(Icon::CircleAlert, c.warning, problem),
            None => metadata(Icon::Box, c.sub, p.unity().to_owned()),
        };
        let meta = div()
            .flex()
            .items_center()
            .h(px(19.))
            .mt(px(2.))
            .gap(px(if tight { 10. } else { 15. }))
            .text_size(px(if tight { 12. } else { 12.8 }))
            .child(version)
            .child(metadata(Icon::Clock3, c.sub, self.modified(p)));
        let h = s.control - 3.;
        let backup = s.inner > 930.
            || (s.inner <= 795. && s.inner > 696.)
            || (s.inner <= 470. && width > 296.);
        let actions = div()
            .flex()
            .items_center()
            .mt(px(if s.compact {
                10.
            } else if tight {
                13.
            } else {
                16.
            }))
            .gap(px(if tight { 6. } else { 8. }))
            .child(
                self.launch(p, c, h, false, cx)
                    .flex_1()
                    .px(px(6.))
                    .gap(px(5.))
                    .text_size(px(13.)),
            )
            .child(
                self.manage_button(p, c, h, false, cx)
                    .w(gpui::relative(if backup { 0.37 } else { 0.43 }))
                    .px(px(5.))
                    .text_size(px(13.)),
            )
            .when(backup, |b| {
                b.child(self.backup_action(p, c, h, Tone::Solid, false, cx))
            });
        self.project_container(p, cx)
            .flex_col()
            .w(px(width))
            .rounded(px(14.))
            .bg(c.card)
            .overflow_hidden()
            .border_1()
            .border_color(if selected { c.accent } else { c.border })
            .hover(move |d| d.border_color(c.accent.opacity(0.55)))
            .child(photo)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(pad - 1.))
                    .pb(px(pad - 1.))
                    .pt(px(if s.compact {
                        8.
                    } else if tight {
                        10.
                    } else {
                        12.
                    }))
                    .child(name)
                    .child(meta)
                    .child(actions),
            )
    }
}
