// SPDX-License-Identifier: MPL-2.0

//! Shared controls for resource pages.
use super::*;
use crate::packages::{local::Filter as LocalFilter, sources::Filter as SourceFilter};
use gpui::rgba;
use style::Tone;

pub(super) fn line() -> Div {
    div().flex().items_center().min_w_0()
}
pub(super) fn column() -> Div {
    div().flex().flex_col().min_w_0()
}

pub(super) fn switch(c: Palette, visible: bool) -> Div {
    use gpui::{AnimationExt, SpringAnimation, SpringConfig};
    let offset = px(if visible { 15. } else { 0. });
    let knob = div().size(px(15.)).rounded_full().bg(if visible {
        c.on_accent
    } else {
        gpui::rgb(0xffffff)
    });
    let track = line()
        .rounded_full()
        .w(px(36.))
        .h(px(21.))
        .p(px(3.))
        .bg(if visible { c.accent } else { c.dim });
    if !c.motion {
        return track.child(knob.ml(offset));
    }
    // New switches start at the selected position. GPUI also respects
    // the platform's reduced motion preference when the target changes.
    let animation = SpringAnimation::new(SpringConfig::new(1400., 75., 1.)).to(offset);
    track.child(knob.with_spring("switch-position", animation, |d, x| d.ml(x)))
}

impl ProjectsView {
    pub(in crate::projects_view) fn connect_packages(&mut self, cx: &mut Context<Self>) {
        let screen = self.packages.as_mut().unwrap();
        screen.search_fh.get_or_insert_with(|| cx.focus_handle());
        // The worker queues the result before waking this view. No idle frame
        // loop or network polling is needed, even while a download is pending.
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
    pub(super) fn resource_toolbar(
        &self,
        counts: [usize; 3],
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = self.packages.as_ref().unwrap();
        let search = screen.search_fh.as_ref().unwrap().clone();
        let local = screen.tab() == PackagesTab::UserPackages;
        let templates = screen.tab() == PackagesTab::Templates;
        let stacked = s.inner
            < if templates {
                541.
            } else if local {
                550.
            } else {
                585.
            };
        let labels = if templates {
            [
                c.language.ui("common.all"),
                c.language.ui("packages.favorites"),
                "",
            ]
        } else if local {
            [
                c.language.ui("common.all"),
                c.language.ui("library.in_use"),
                c.language.ui("library.unused"),
            ]
        } else {
            [
                c.language.ui("common.all"),
                c.language.ui("repositories.visible"),
                c.language.ui("repositories.hidden"),
            ]
        };
        let current = if templates {
            usize::from(self.library.templates.favorites)
        } else if local {
            screen.local.filter as usize
        } else {
            screen.sources.filter as usize
        };
        let filters = line()
            .flex_shrink_0()
            .gap(px(2.))
            .rounded(px(9.))
            .p(px(3.))
            .bg(c.field)
            .border_1()
            .border_color(c.border)
            .h(px(s.control))
            .when(stacked, |d| d.w_full())
            .children(
                labels
                    .into_iter()
                    .take(if templates { 2 } else { 3 })
                    .enumerate()
                    .map(|(index, title)| {
                        let selected = current == index;
                        line()
                            .id(("source-filter", index))
                            .control(title, c)
                            .aria_toggled(selected.into())
                            .h_full()
                            .justify_center()
                            .gap(px(if s.inner <= 365. { 4. } else { 8. }))
                            .px(px(if s.inner <= 365. { 4. } else { 13. }))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(stacked, |d| d.flex_grow(1.).min_w_0())
                            .when(selected, |d| {
                                if c.base.r < 0.5 {
                                    d.bg(c.hover)
                                } else {
                                    d.bg(c.wash)
                                }
                            })
                            .when(!selected, |d| d.hover(move |d| d.bg(c.soft)))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected {
                                if c.base.r < 0.5 { c.text } else { c.accent }
                            } else {
                                c.sub
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .text_center()
                                    .line_height(px(13.))
                                    .line_clamp(2)
                                    .child(title),
                            )
                            .when(!templates, |d| {
                                d.child(
                                    div()
                                        .text_color(if selected { c.accent } else { c.sub })
                                        .text_size(px(12.))
                                        .child(counts[index].to_string()),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let screen = this.packages.as_mut().unwrap();
                                if templates {
                                    this.library.templates.favorites = index == 1;
                                    this.library.templates.scroll.set_offset(Default::default());
                                } else if local {
                                    screen.local.filter =
                                        [LocalFilter::All, LocalFilter::InUse, LocalFilter::Unused]
                                            [index];
                                    screen.local.scroll.set_offset(Default::default());
                                } else {
                                    screen.sources.filter = [
                                        SourceFilter::All,
                                        SourceFilter::Visible,
                                        SourceFilter::Hidden,
                                    ][index];
                                    screen.sources.scroll.set_offset(Default::default());
                                }
                                cx.notify();
                            }))
                    }),
            );
        let mut bar = line()
            .gap(px(if s.pad <= 15. { 8. } else { 11. }))
            .w_full()
            .flex_shrink_0()
            .child(self.workspace_search(search, c, s, window, cx));
        let (inline, below) = if stacked {
            (None, Some(filters))
        } else {
            (Some(filters), None)
        };
        bar = bar
            .children(inline)
            .child(self.display_trigger(c, s, window, cx).ml_auto());

        column()
            .flex_shrink_0()
            .gap(px(8.))
            .child(bar)
            .children(below)
    }
}

pub(super) struct ResourceDialog {
    pub title: &'static str,
    pub width: f32,
    pub body: Div,
    pub focus: FocusHandle,
    pub locked: bool,
    pub cancel: &'static str,
    pub buttons: Vec<Stateful<Div>>,
}

impl ProjectsView {
    pub(super) fn dismiss_resource_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_form().is_some() {
            self.dismiss_preferences(window, cx);
            return;
        }
        if self.template_modal_open() {
            self.dismiss_template(window, cx);
            return;
        }
        let screen = self.packages.as_mut().unwrap();
        if !screen.cancel_dialog() {
            return;
        }
        screen.local.dismiss();
        self.library.query_selected = false;
        window.blur(cx);
        cx.notify();
    }

    pub(super) fn resource_dialog(
        &self,
        mut dialog: ResourceDialog,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let waiting = self.incoming.len();
        if waiting > 0 && (self.native_repositories_open() || self.native_templates_open()) {
            let message = c.language.quantity("library.waiting", waiting);
            dialog.body = dialog.body.child(
                div()
                    .pt(px(6.))
                    .text_size(px(12.5))
                    .text_color(c.sub)
                    .child(message),
            );
        }
        self.dialog_surface(dialog, c, s, window, cx, Self::dismiss_resource_dialog)
    }

    pub(super) fn dialog_surface(
        &self,
        dialog: ResourceDialog,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
        dismiss: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> Option<Stateful<Div>> {
        let height = window.viewport_size().height - px(32.);
        let width = window.viewport_size().width;
        let pad = if width < px(490.) { 15. } else { 24. };
        let footer = line()
            .flex_wrap()
            .flex_shrink_0()
            .border_t_1()
            .border_color(c.border)
            .bg(c.field)
            .rounded_b(px(15.))
            .justify_end()
            .gap(px(10.))
            .px(px(pad))
            .py(px(16.))
            .when(!dialog.locked, |d| {
                d.child(
                    c.button(
                        "close-source-dialog",
                        dialog.cancel,
                        None,
                        Tone::Outline,
                        s.control,
                    )
                    .debug_selector(|| "close-source-dialog".into())
                    .on_click(cx.listener(move |this, _, window, cx| dismiss(this, window, cx))),
                )
            });
        let footer = footer.children(dialog.buttons);
        let modal = column()
            .id("source-dialog")
            .tab_group()
            .role(gpui::Role::Dialog)
            .aria_label(dialog.title)
            .focus_scope(&dialog.focus)
            .max_h(height)
            .w(px(dialog.width).min(width - px(24.)))
            .border_1()
            .border_color(c.border)
            .rounded(px(16.))
            .overflow_hidden()
            .shadow_xl()
            .bg(c.card)
            .text_color(c.text)
            .text_size(px(14.))
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    if !dialog.locked {
                        dismiss(this, w, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .child(
                line()
                    .flex_shrink_0()
                    .justify_between()
                    .pt(px(21.))
                    .pb(px(20.))
                    .pl(px(pad))
                    .pr(px(pad - 6.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(dialog.title),
                    )
                    .when(!dialog.locked, |d| {
                        d.child(
                            c.button("cancel-source", "", Some(Icon::X), Tone::Bare, 32.)
                                .aria_label(c.language.ui("library.close_dialog"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    dismiss(this, window, cx)
                                })),
                        )
                    }),
            )
            .child(
                column()
                    .id(dialog.title)
                    .min_h_0()
                    .overflow_y_scroll()
                    .scroll_controls(&self.library.navigation.dialog_scroll)
                    .px(px(pad))
                    .pb(px(22.))
                    .child(dialog.body.flex_shrink_0()),
            )
            .when(!dialog.locked, |d| d.child(footer));
        Some(
            div()
                .id("sources-shade")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_center()
                .items_center()
                .bg(rgba(0x03050db5))
                .child(modal),
        )
    }
}
