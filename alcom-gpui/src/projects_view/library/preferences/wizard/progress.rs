// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{Image, ImageFormat, ObjectFit, StyledImage, img, relative, rgb, rgba};
use std::sync::LazyLock;

static SUNSET: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("sunset.png").to_vec(),
    ))
});

fn scene(mobile: bool) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(relative(if mobile { 1. } else { 0.62 }))
        .child(
            img(SUNSET.clone())
                .size_full()
                .absolute()
                .object_fit(ObjectFit::Cover),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .w_full()
                .h(relative(0.46))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x0a0b1c80), 0.),
                    linear_color_stop(rgba(0x0a0b1c00), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .w_full()
                .h(relative(0.54))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x11151f00), 0.),
                    linear_color_stop(rgb(0x11151f), 0.96),
                )),
        )
}

impl Page {
    pub(super) fn progress(
        self,
        nav: &SetupNav,
        accent: LibraryAccent,
        width: f32,
        height: f32,
        side: f32,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let mobile = self.s.mobile;
        let pad = if mobile {
            self.s.pad
        } else if width <= 930. {
            28.
        } else {
            (width * 0.038).clamp(26., 62.)
        };
        let brand = line()
            .gap(px(if mobile { 8. } else { 11. }))
            .text_color(rgb(0xffffff))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_size(px(if mobile { 17. } else { 22. }))
            .child(
                style::logo()
                    .text_color(rgb(0x76ebcd))
                    .when(mobile, |d| d.w(px(27.)).h(px(29.))),
            )
            .child("ALCOM");
        let step = match accent {
            LibraryAccent::Mint => rgb(0x71e8ca),
            LibraryAccent::Blue => rgb(0xabc5ff),
            LibraryAccent::Lilac => rgb(0xd5bbff),
        };
        let count = nav.pages.len() + 1;
        let row = if mobile {
            34.
        } else {
            let height = height - 2. * pad;
            let target = if self.s.compact {
                (height * 0.06).clamp(38., 62.)
            } else {
                (height * 0.065).clamp(44., 68.)
            };
            target.min(((height - 54.) / count as f32).max(34.))
        };
        let size = if mobile { 26. } else { 28. };
        let steps = nav
            .pages
            .iter()
            .copied()
            .map(Some)
            .chain([None])
            .enumerate()
            .map(|(i, page)| {
                let current = nav.page == page;
                let done = page.is_some_and(|p| p.is_finished(nav.flags));
                let ink = if current {
                    rgb(0xffffff)
                } else if done {
                    rgb(0xc2c7d5)
                } else {
                    rgb(0xabb5c7)
                };
                let circle = line()
                    .size(px(size))
                    .flex_shrink_0()
                    .rounded_full()
                    .justify_center()
                    .border_1()
                    .border_color(if done || current { step } else { rgb(0x414a5e) })
                    .bg(if current {
                        step
                    } else if done {
                        rgb(0x11151f).blend(step.opacity(0.11))
                    } else {
                        rgb(0x171c28)
                    })
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current { rgb(0x102225) } else { ink })
                    .when(done && !current, |d| d.child(mark(Icon::Check, 15., step)))
                    .when(!done || current, |d| d.child((i + 1).to_string()));
                let last = i + 1 == count;
                line()
                    .id(("setup-step", i))
                    .role(gpui::Role::ListItem)
                    .aria_label(label(page, self.c.language))
                    .aria_selected(current)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .relative()
                    .flex_shrink_0()
                    .h(px(row))
                    .debug_selector(move || format!("setup-step-{i}"))
                    .when(mobile && !last, |d| d.flex_1())
                    .when(!mobile, |d| d.gap(px(14.)))
                    .text_color(ink)
                    .when(!last, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bg(if done { step } else { rgb(0x394050) })
                                .when(mobile, |l| {
                                    l.h(px(1.))
                                        .left(px(size + 4.))
                                        .right(px(4.))
                                        .top(px(row / 2.))
                                })
                                .when(!mobile, |l| {
                                    l.w(px(1.))
                                        .left(px(size / 2.))
                                        .top(px((row + size) / 2. + 3.))
                                        .h(px((row - size - 6.).max(0.)))
                                }),
                        )
                    })
                    .when(current, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(-5.))
                                .top(px((row - size) / 2. - 5.))
                                .size(px(size + 10.))
                                .rounded_full()
                                .bg(step.opacity(0.13)),
                        )
                    })
                    .child(circle)
                    .when(!mobile, |d| {
                        d.font_weight(if current {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(label(page, self.c.language))
                    })
                    .when_some(page.filter(|_| done && !current), |d, page| {
                        d.control(label(Some(page), self.c.language), self.c)
                            .cursor_pointer()
                            .hover(|d| d.text_color(rgb(0xffffff)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.setup.as_mut().unwrap().goto(page);
                                cx.notify();
                            }))
                    })
            });
        let list = if mobile { line().mx(px(6.)) } else { column() };
        column()
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(rgb(0x11151f))
            .when(mobile, |d| {
                d.h(px(148.)).px(px(pad)).pt(px(14.)).pb(px(16.))
            })
            .when(!mobile, |d| d.h_full().w(px(side)).p(px(pad)))
            .child(scene(mobile))
            .child(brand)
            .child(list.mt_auto().flex_shrink_0().children(steps))
    }
}
