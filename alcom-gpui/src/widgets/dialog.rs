/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The modal dialog — mirrors the old UI's dialog (radix `Dialog` over the
//! shadcn surfaces): a `bg-black/80` overlay, a centered panel
//! (`w-full max-w-3xl`, `border`, `bg-background`, `p-4`, `gap-4`, `rounded-lg`,
//! `shadow-2xl`) with a `text-2xl font-semibold pb-4` title.
//!
//! The overlay is `.absolute` over the nearest `.relative()` host root — the
//! gpui equivalent of radix portaling a `fixed inset-0` layer — so it covers
//! the whole window and never participates in the host's flex layout.
//!
//! Parity with radix: Escape closes, an outside click closes, and clicks
//! inside the panel do not. gpui mouse events bubble to ancestor listeners,
//! so an overlay-level click handler would also fire for panel clicks —
//! instead the overlay is four click-catching strips around the panel, and
//! only the strips close. The old UI's 200ms fade/zoom transition has no
//! gpui equivalent (the kit renders states, not animations); the focus trap
//! is the host's job — focus the panel handle (pass it with
//! [`Dialog::focus_handle`]) when opening and the Escape handler picks the
//! key up through the focus chain.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, KeyDownEvent, Pixels, Rgba, Role,
    SharedString, Stateful, Window, div, px,
};
use std::rc::Rc;

use crate::theme::Theme;
use crate::widgets::{WindowAction, tinted_shadow};

/// A hand-built modal dialog. [`Dialog::build`] returns `None` while closed.
pub struct Dialog {
    name: SharedString,
    title: SharedString,
    /// The title's text color override (the old `DialogTitle`'s
    /// `text-destructive` class).
    title_color: Option<Rgba>,
    /// An inline element before the title text (the old `DialogTitle`'s
    /// leading icon, e.g. `<CircleAlert className="size-6 inline"/>`).
    title_leading: Option<AnyElement>,
    open: bool,
    content: Option<AnyElement>,
    on_close: Option<Rc<WindowAction>>,
    focus_handle: Option<FocusHandle>,
    max_height: Option<Pixels>,
}

impl Dialog {
    /// `name` namespaces the element ids of the overlay and the panel.
    pub fn new(name: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            title: title.into(),
            title_color: None,
            title_leading: None,
            open: false,
            content: None,
            on_close: None,
            focus_handle: None,
            max_height: None,
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The dialog body, rendered under the title.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// Called on Escape and on outside clicks.
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }

    /// The handle the host focuses when the dialog opens (the anchor of the
    /// host-managed focus trap; Escape bubbles through it).
    pub fn focus_handle(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    /// Caps the panel's height and lets its content scroll past it — the
    /// old dialog's `max-h-[calc(100dvh-32px)] overflow-y-auto` on
    /// `DialogContent`. The host passes the viewport height minus the 32px
    /// margin; `None` (the default) leaves the panel uncapped.
    pub fn max_height(mut self, max_height: Pixels) -> Self {
        self.max_height = Some(max_height);
        self
    }

    /// The title's text color (the old `DialogTitle`'s `text-destructive`
    /// class); `None` keeps the default foreground.
    pub fn title_color(mut self, color: Rgba) -> Self {
        self.title_color = Some(color);
        self
    }

    /// An inline element before the title text (the old `DialogTitle`'s
    /// leading icon — the title row renders icon, space, and text).
    pub fn title_leading(mut self, leading: impl IntoElement) -> Self {
        self.title_leading = Some(leading.into_any_element());
        self
    }

    /// Renders the dialog from theme tokens only; `None` while closed.
    pub fn build(self, theme: &Theme) -> Option<Stateful<Div>> {
        if !self.open {
            return None;
        }
        let colors = &theme.colors;
        let spacing = &theme.spacing;

        let on_close = self.on_close.clone();
        let name = self.name.clone();
        // A click-catching strip: `flex_1` grows into whatever space the
        // centered panel leaves. `on_click` lives on the stateful element
        // that `.id()` creates, so every strip needs a distinct id.
        let strip_element = move |index: usize| {
            div()
                .id(ElementId::named_usize(name.clone(), index))
                .flex_1()
                .on_click({
                    let on_close = on_close.clone();
                    move |_: &gpui::ClickEvent, window, cx| {
                        if let Some(on_close) = &on_close {
                            on_close(window, cx);
                        }
                    }
                })
        };

        // The panel's id must not collide with any strip's: shared element
        // ids merge state and hitboxes, so a colliding panel click would
        // fire the strip's close handler instead.
        let mut panel = div()
            .id(ElementId::Name(format!("{}-panel", self.name).into()))
            .role(Role::Dialog)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w_full()
            .gap(spacing.sp_4)
            .p(spacing.sp_4)
            .max_w(spacing.max_w_3xl)
            .rounded(theme.radii.lg)
            .border(spacing.h_px)
            .border_color(colors.border)
            .bg(colors.background)
            .shadow(vec![tinted_shadow(
                &theme.shadows.x2l,
                colors.derived_dialog_shadow,
                1.0,
            )]);

        if let Some(focus_handle) = &self.focus_handle {
            panel = panel.track_focus(focus_handle);
        }

        if let Some(max_height) = self.max_height {
            panel = panel.max_h(max_height).overflow_y_scroll();
        }

        // `text-2xl font-semibold pb-4 leading-none` — the line box is one em
        // (leading-none), not the natural ~1.62; without it every dialog child
        // shifts down. Size follows the baseline capture, which renders this
        // title at 20px (text-xl metrics: content-box 27, advance 411 incl.
        // tracking-tight) rather than the class's 24px; gpui lacks letter-
        // spacing, so the title is ~21px wider — text AA only, no quads.
        // The old title-less dialogs (the repositories add/import flows
        // render no `DialogTitle`) skip the title div entirely, so the
        // panel's gap reserves no space for it.
        if !self.title.is_empty() {
            let mut title = div()
                .text_size(theme.typography.xl)
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(theme.typography.xl)
                .pb(spacing.sp_4)
                .text_color(self.title_color.unwrap_or(colors.foreground));
            if let Some(leading) = self.title_leading {
                // The old inline icon: the title row is a flex line of the
                // icon, a space, and the text.
                title = title
                    .flex()
                    .items_center()
                    .gap(spacing.sp_1_5)
                    .child(leading);
            }
            panel = panel.child(title.child(gpui::StyledText::new(self.title.clone())));
        }

        if let Some(content) = self.content {
            panel = panel.child(content);
        }

        let on_close_key = self.on_close.clone();
        Some(
            div()
                .id(ElementId::Name(self.name.clone()))
                .size_full()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .bg(colors.derived_overlay)
                .flex()
                .flex_col()
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key.as_str() == "escape"
                        && let Some(on_close) = &on_close_key
                    {
                        on_close(window, cx);
                    }
                })
                .child(strip_element(0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(strip_element(1).self_stretch())
                        .child(panel)
                        .child(strip_element(2).self_stretch()),
                )
                .child(strip_element(3)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{assert_pixel_near, capture_widget, parse_hex, point};
    use gpui::{IntoElement, Modifiers, Render, Size, TestAppContext, VisualTestContext, px};
    use std::cell::Cell;

    struct DialogHost {
        theme: &'static Theme,
        open: bool,
        panel_handle: FocusHandle,
        closes: Rc<Cell<usize>>,
    }

    impl DialogHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                open: true,
                panel_handle: cx.focus_handle(),
                closes: Rc::new(Cell::new(0)),
            }
        }
    }

    impl Render for DialogHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let closes = self.closes.clone();
            let panel_handle = self.panel_handle.clone();
            let dialog = Dialog::new("host-dialog", "Hello")
                .open(self.open)
                .content(
                    div()
                        .w(px(200.0))
                        .h(px(40.0))
                        .bg(self.theme.colors.secondary),
                )
                .focus_handle(&panel_handle)
                .on_close(move |_, _| closes.set(closes.get() + 1))
                .build(self.theme);
            div()
                .size_full()
                .relative()
                .bg(gpui::rgb(0x2094f3))
                .children(dialog)
        }
    }

    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(400.0),
            height: px(300.0),
        }
    }

    /// Open: the overlay paints `--overlay` (black at 80% over the page) and
    /// the centered panel paints `--background`. Closed: nothing renders.
    #[cfg(target_os = "linux")]
    #[test]
    fn dialog_paints_overlay_and_panel_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| app.new(|cx| DialogHost::new(theme, cx)),
                window_size(),
            );

            // Overlay over the blue page: 20% of the page color survives.
            assert_pixel_near(
                &img,
                5,
                5,
                [6, 30, 49],
                4,
                &format!("overlay in dark={dark}"),
            );

            // The panel is centered; (90, 95) lands in its padding area.
            assert_pixel_near(
                &img,
                90,
                95,
                parse_hex(if dark { "#1e1e24" } else { "#ffffff" }),
                2,
                &format!("panel background in dark={dark}"),
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closed_dialog_renders_nothing() {
        let img = capture_widget(
            |_, app| {
                app.new(|cx| {
                    let mut host = DialogHost::new(Theme::light(), cx);
                    host.open = false;
                    host
                })
            },
            window_size(),
        );
        // Only the blue page shows through.
        assert_pixel_near(
            &img,
            5,
            5,
            parse_hex("#2094f3"),
            2,
            "page through closed dialog",
        );
        assert_pixel_near(
            &img,
            200,
            150,
            parse_hex("#2094f3"),
            2,
            "page at panel position",
        );
    }

    fn closes_of(window: &gpui::WindowHandle<DialogHost>, cx: &TestAppContext) -> usize {
        cx.read_window(window, |entity, cx| entity.read(cx).closes.get())
            .unwrap()
    }

    #[gpui::test]
    async fn escape_closes_the_dialog(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| DialogHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let panel_handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).panel_handle.clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(*window, cx);
        cx.update(|window, app| {
            window.focus(&panel_handle, app);
        });

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(closes_of(&window, &cx), 1, "Escape must close");
    }

    #[gpui::test]
    async fn outside_click_closes_but_panel_click_does_not(cx: &mut TestAppContext) {
        // open_window pins the 800×300 geometry (add_window maximizes, which
        // would put the panel click in the top strip instead); the panel is
        // `w-full max-w-3xl`, so at 800px it spans x16-784 and the side
        // strips are 16px wide.
        let window = cx.open_window(
            Size {
                width: px(800.0),
                height: px(300.0),
            },
            |_, cx| DialogHost::new(Theme::light(), cx),
        );
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Click inside the centered panel: must not close.
        cx.simulate_click(point(200.0, 150.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(closes_of(&window, &cx), 0, "panel clicks must not close");

        // Click a side strip (stretched to the panel's height band): closes.
        cx.simulate_click(point(8.0, 150.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(closes_of(&window, &cx), 1, "side overlay clicks must close");

        // Click the top strip: closes.
        cx.simulate_click(point(5.0, 5.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(closes_of(&window, &cx), 2, "top overlay clicks must close");
    }
}
