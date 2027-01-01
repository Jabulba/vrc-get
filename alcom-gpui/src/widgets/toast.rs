/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The toast widgets — mirror the old UI's bundled `react-toastify`
//! v11.2.0. The old UI ships the library and renders toasts from it
//! (log-entry errors/warnings in `components/providers.tsx` and the
//! repository flows), all on `theme="light"`; it overrides the
//! library's variables in `app/globals.css`, so the parity target is
//! the library's default (light) theme with those overrides:
//!
//! - Every kind paints `--background` with `--foreground` text (the old
//!   UI maps `--toastify-color-light` / `--toastify-text-color-light` to
//!   the app tokens); a kind's color appears only in its icon and the
//!   progress strip. Geometry: `--toastify-toast-width` (320px) wide,
//!   `--toastify-toast-min-height` (64px) minimum,
//!   `--toastify-toast-padding` (14px), `--toastify-toast-bd-radius`
//!   (6px), shadow `0 4px 12px` in `--primary` at 5% (the old UI's
//!   override — `derived_toast_shadow`). Text inherits plain at
//!   `text-base` (the library sets no font size/weight; the old UI only
//!   overrides the family). Titles arrive as styled text — the old toasts
//!   render them through `tc()`, which keeps the `<b>` / `<br>` markup
//!   (i18n.ts).
//! - Colored kinds (Success, Error, Info, Warning) lead with a 22px
//!   icon — react-toastify's own check-circle / exclamation-circle /
//!   info-circle / warning-triangle paths (MIT © Fadi Khadra), filled
//!   with the kind color: `--success`, `--destructive` (the old UI maps
//!   `--toastify-color-error`), `--toast-info` (`#3498db`, library
//!   default — the old UI's override is commented out), `--toast-warning`
//!   (`#f1c40f`, likewise). `Normal` renders no icon (the library
//!   renders none for the default type). gpui paints svgs as alpha-mask
//!   silhouettes tinted with the element's text color, so the icon and
//!   close colors ride on `text_color`.
//! - The close button (on by default) is the library's 14×16 `×` svg
//!   (fill `currentColor` — the old UI maps it to `--foreground`), inset
//!   6px top/right, resting opacity 0.3, 1.0 on hover/focus. Clicking
//!   anywhere on the toast closes it (`closeOnClick`). The library stops
//!   propagation on the close button; gpui bubbles clicks to ancestors,
//!   so a close click also reaches the toast's own handler — hosts remove
//!   by id, making the second call a no-op. The close button is
//!   focusable (the library's is a `<button>`); hosts pass a
//!   `FocusHandle` via [`Toast::close_handle`] / [`ToastStack::close_handles`].
//! - The progress strip (`--wrp`: 5px at the bottom, bottom radii,
//!   overflow hidden) holds a full-width trail at layer opacity 0.2
//!   (`--toastify-color-progress-bgo`) and the bar at layer opacity 0.7;
//!   the bar shrinks from the right with `remaining` (the library animates
//!   `scaleX` over `autoClose`, default 3000ms — the kit has no animation
//!   layer, the host drives `remaining`; residual for #012+). Colored
//!   kinds paint both layers with the kind color
//!   (`--toastify-color-progress-*` ← the kind colors); `Normal` paints
//!   the rainbow (`--toastify-color-progress-light`:
//!   `linear-gradient(to right, #4cd964, #5ac8fa, #007aff, #34aadc,
//!   #5856d6, #ff2d55)` — gpui gradients take two stops, so it renders as
//!   five adjacent two-stop segments).
//! - [`ToastStack`] is the container: bottom-right, oldest on top
//!   (`newestOnTop` default false). The library gives *every* toast a
//!   `margin-bottom: 1rem`, so the stack clears the `--toastify-toast-offset`
//!   (16px) edge by offset + gap (32px): the flex gap stands in for the
//!   inter-toast margin and the extra offset for the last toast's margin.
//!   The host root should be `relative` so the stack positions against it.

use std::rc::Rc;

use gpui::accesskit::Live;
use gpui::prelude::*;
use gpui::{
    App, Div, ElementId, FocusHandle, Rgba, Role, SharedString, Stateful, StyledText, TextRun,
    Window, div, linear_color_stop, linear_gradient, px, relative, svg,
};

use crate::theme::Theme;
use crate::widgets::{IndexAction, live_region, tinted_shadow};

/// react-toastify's icon and close-glyph path data, verbatim from the
/// library's dist bundle (react-toastify v11.2.0, MIT © Fadi Khadra).
const CLOSE_X_PATH: &str = "M7.71 8.23l3.75 3.75-1.48 1.48-3.75-3.75-3.75 3.75L1 11.98l3.75-3.75L1 4.48 2.48 3l3.75 3.75L9.98 3l1.48 1.48-3.75 3.75z";
const SUCCESS_PATH: &str = "M12 0a12 12 0 1012 12A12.014 12.014 0 0012 0zm6.927 8.2l-6.845 9.289a1.011 1.011 0 01-1.43.188l-4.888-3.908a1 1 0 111.25-1.562l4.076 3.261 6.227-8.451a1 1 0 111.61 1.183z";
const ERROR_PATH: &str = "M11.983 0a12.206 12.206 0 00-8.51 3.653A11.8 11.8 0 000 12.207 11.779 11.779 0 0011.8 24h.214A12.111 12.111 0 0024 11.791 11.766 11.766 0 0011.983 0zM10.5 16.542a1.476 1.476 0 011.449-1.53h.027a1.527 1.527 0 011.523 1.47 1.475 1.475 0 01-1.449 1.53h-.027a1.529 1.529 0 01-1.523-1.47zM11 12.5v-6a1 1 0 012 0v6a1 1 0 11-2 0z";
const INFO_PATH: &str = "M12 0a12 12 0 1012 12A12.013 12.013 0 0012 0zm.25 5a1.5 1.5 0 11-1.5 1.5 1.5 1.5 0 011.5-1.5zm2.25 13.5h-4a1 1 0 010-2h.75a.25.25 0 00.25-.25v-4.5a.25.25 0 00-.25-.25h-.75a1 1 0 010-2h1a2 2 0 012 2v4.75a.25.25 0 00.25.25h.75a1 1 0 110 2z";
const WARNING_PATH: &str = "M23.32 17.191L15.438 2.184C14.728.833 13.416 0 11.996 0c-1.42 0-2.733.833-3.443 2.184L.533 17.448a4.744 4.744 0 000 4.368C1.243 23.167 2.555 24 3.975 24h16.05C22.22 24 24 22.044 24 19.632c0-.904-.251-1.746-.68-2.44zm-9.622 1.46c0 1.033-.724 1.823-1.698 1.823s-1.698-.79-1.698-1.822v-.043c0-1.028.724-1.822 1.698-1.822s1.698.79 1.698 1.822v.043zm.039-12.285l-.84 8.06c-.057.581-.408.943-.897.943-.49 0-.84-.367-.896-.942l-.84-8.065c-.057-.624.25-1.095.779-1.095h1.91c.528.005.84.476.784 1.1z";

/// Formats an opaque color as `#rrggbb` for svg fill attributes.
fn svg_fill(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8
    )
}

/// The kind icon as svg bytes, or `None` for kinds without an icon
/// (react-toastify renders none for the default type). The library's
/// kind paths carry no `fill-rule`; the letter subpaths wind against the
/// circle/triangle, so nonzero winding cuts them out.
fn kind_icon(kind: ToastKind, color: Rgba) -> Option<Vec<u8>> {
    let path = match kind {
        ToastKind::Success => SUCCESS_PATH,
        ToastKind::Error => ERROR_PATH,
        ToastKind::Info => INFO_PATH,
        ToastKind::Warning => WARNING_PATH,
        ToastKind::Normal => return None,
    };
    Some(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path fill='{fill}' d='{path}'/></svg>",
            fill = svg_fill(color),
        )
        .into_bytes(),
    )
}

/// The close button's `×` (viewBox `0 0 14 16`, `fill-rule: evenodd`),
/// verbatim from the library's dist bundle (MIT © Fadi Khadra). The
/// library fills it with `currentColor`; the old UI maps that to
/// `--foreground`.
fn close_icon(color: Rgba) -> Vec<u8> {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 14 16'><path fill-rule='evenodd' fill='{fill}' d='{path}'/></svg>",
        fill = svg_fill(color),
        path = CLOSE_X_PATH,
    )
    .into_bytes()
}

/// The rainbow progress layer — react-toastify's
/// `--toastify-color-progress-light` is a six-stop `to right` gradient;
/// gpui gradients take two stops, so it renders as five adjacent
/// segments, each interpolating between neighbouring stops.
fn rainbow_layer(stops: [Rgba; 6], alpha: f32) -> Div {
    let mut layer = div().flex().size_full().opacity(alpha);
    for pair in stops.windows(2) {
        layer = layer.child(div().w(relative(0.2)).h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(pair[0], 0.0),
            linear_color_stop(pair[1], 1.0),
        )));
    }
    layer
}

/// The toast kind — maps to the old UI's react-toastify `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
    Warning,
    Normal,
}

/// One toast's data. The host owns the list and drives `remaining`
/// (0.0–1.0); the widget renders whatever state it is given.
pub struct ToastData {
    /// Stable identity for element ids and close callbacks.
    pub id: usize,
    pub kind: ToastKind,
    pub title: SharedString,
    /// The title's inline styling runs — the old `tc()` markup (`<b>`,
    /// …). The runs must exactly cover the title text.
    pub title_runs: Option<Vec<TextRun>>,
    pub description: Option<SharedString>,
    /// Fraction of the auto-close lifetime left (1.0 = just shown).
    pub remaining: f32,
}

impl ToastData {
    pub fn new(id: usize, kind: ToastKind, title: impl Into<SharedString>) -> Self {
        Self {
            id,
            kind,
            title: title.into(),
            title_runs: None,
            description: None,
            remaining: 1.0,
        }
    }

    pub fn with_description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The title's inline styling runs — the old `tc()` markup.
    pub fn with_title_runs(mut self, runs: Vec<TextRun>) -> Self {
        self.title_runs = Some(runs);
        self
    }

    pub fn with_remaining(mut self, remaining: f32) -> Self {
        self.remaining = remaining;
        self
    }
}

/// One toast, rendered from theme tokens only.
pub struct Toast<'a> {
    data: &'a ToastData,
    language: crate::i18n::Language,
    on_close: Option<Rc<IndexAction>>,
    close_handle: Option<FocusHandle>,
}

impl<'a> Toast<'a> {
    pub fn new(data: &'a ToastData) -> Self {
        Self {
            data,
            language: crate::i18n::Language::En,
            on_close: None,
            close_handle: None,
        }
    }

    /// Called with the toast id when the toast (or its close button) is
    /// clicked. `closeOnClick` parity.
    pub fn on_close(mut self, on_close: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }

    /// Focus handle for the close button — the library's close button is
    /// a `<button>`, so keyboard users can focus it.
    pub fn close_handle(mut self, handle: FocusHandle) -> Self {
        self.close_handle = Some(handle);
        self
    }

    /// The kind's accent color (icon + progress strip); `Normal` uses
    /// the rainbow instead.
    fn kind_color(&self, theme: &Theme) -> Option<Rgba> {
        let colors = &theme.colors;
        match self.data.kind {
            ToastKind::Success => Some(colors.success),
            ToastKind::Error => Some(colors.destructive),
            ToastKind::Info => Some(colors.toast_info),
            ToastKind::Warning => Some(colors.toast_warning),
            ToastKind::Normal => None,
        }
    }

    /// Renders the toast from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let effects = &theme.effects;
        let id = self.data.id;
        let remaining = self.data.remaining.clamp(0.0, 1.0);
        let on_close = self.on_close.clone();
        let close_on_close = self.on_close.clone();
        let kind_color = self.kind_color(theme);

        // Every kind paints `--background` with `--foreground`; the
        // layout is the library's flex row, items centered, with the gap
        // standing in for the icon's margin-inline-end.
        let mut toast = div()
            .id(ElementId::named_usize("toast", id))
            .role(Role::Alert)
            .aria_label(self.data.title.clone())
            .a11y_synthetic_children(live_region(match self.data.kind {
                ToastKind::Error | ToastKind::Warning => Live::Assertive,
                _ => Live::Polite,
            }))
            .when_some(self.data.description.clone(), |d, text| {
                d.aria_description(text)
            })
            .relative()
            .w(spacing.toast_width)
            .min_h(spacing.toast_min_height)
            .p(spacing.toast_padding)
            .rounded(radii.toast)
            .bg(theme.colors.background)
            .text_color(theme.colors.foreground)
            .flex()
            .flex_row()
            .items_center()
            .gap(spacing.toast_icon_margin)
            .shadow(vec![tinted_shadow(
                &theme.shadows.toast,
                theme.colors.derived_toast_shadow,
                1.0,
            )])
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                if let Some(on_close) = &on_close {
                    on_close(id, window, cx);
                }
            });

        // The kind icon leads (22px; react-toastify renders none for the
        // default type). The svg fill stays the kind color (the alpha
        // mask ignores it; it keeps the intent explicit) — the tint
        // arrives through `text_color`.
        if let Some(color) = kind_color
            && let Some(icon) = kind_icon(self.data.kind, color)
        {
            toast = toast.child(
                div()
                    .id(ElementId::named_usize("toast-icon", id))
                    .w(spacing.toast_icon_width)
                    .h(spacing.toast_icon_width)
                    .flex_shrink_0()
                    .child(svg().data(&icon).text_color(color).w_full().h_full()),
            );
        }

        // Title + optional description; the library sets no font
        // size/weight, so both inherit plain at `text-base`.
        toast = toast.child(
            div()
                .flex()
                .flex_col()
                .gap(spacing.sp_1)
                // The old body div shrinks to the row's remaining width so
                // the title wraps inside the toast; gpui needs the explicit
                // grow/shrink + zero min width to do the same.
                .flex_1()
                .min_w(px(0.0))
                .child({
                    let mut title = StyledText::new(self.data.title.clone());
                    if let Some(runs) = self.data.title_runs.clone() {
                        title = title.with_runs(runs);
                    }
                    div()
                        .text_size(theme.typography.base)
                        .line_height(theme.typography.line_base())
                        .child(title)
                })
                .when_some(self.data.description.clone(), |body, description| {
                    body.child(
                        div()
                            .text_size(theme.typography.base)
                            .line_height(theme.typography.line_base())
                            .child(StyledText::new(description)),
                    )
                }),
        );

        // Close button: the library's 14×16 `×` svg inset 6px, resting
        // opacity 0.3, 1.0 on hover/focus.
        let close = div()
            .id(ElementId::named_usize("toast-close", id))
            .debug_selector(move || format!("toast-close-{id}"))
            .role(Role::Button)
            .aria_label(self.language.ui("errors.dismiss_notification"))
            .a11y_synthetic_children(live_region(Live::Off))
            .focus_visible(|d| d.opacity(1.0))
            .absolute()
            .top(spacing.toast_close_inset)
            .right(spacing.toast_close_inset)
            .w(spacing.toast_close_width)
            .h(spacing.toast_close_height)
            .flex()
            .items_center()
            .justify_center()
            .opacity(effects.toast_close_opacity)
            .cursor_pointer()
            .hover(|style| style.opacity(effects.toast_close_opacity_hover))
            .on_click(move |_, window, cx| {
                // The library stops propagation here; gpui bubbles, so
                // the toast's own handler also fires — closing twice by
                // the same id is a host no-op.
                if let Some(close_on_close) = &close_on_close {
                    close_on_close(id, window, cx);
                }
            })
            .child(
                svg()
                    .data(&close_icon(theme.colors.foreground))
                    .text_color(theme.colors.foreground)
                    .w_full()
                    .h_full(),
            );
        let close = match self.close_handle {
            Some(handle) => close.track_focus(&handle.tab_stop(true)).into_any_element(),
            None => close.into_any_element(),
        };
        toast = toast.child(close);

        // Progress strip: full-width trail + shrinking bar, every kind.
        let strip = div()
            .id(ElementId::named_usize("toast-progress", id))
            .absolute()
            .bottom(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(spacing.toast_progress_height)
            .rounded_b(radii.toast)
            .overflow_hidden();
        let strip = match kind_color {
            Some(color) => strip
                .child(
                    div()
                        .size_full()
                        .bg(color.opacity(effects.toast_progress_trail_alpha)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .h(spacing.toast_progress_height)
                        .w(relative(remaining))
                        .bg(color.opacity(effects.toast_progress_bar_alpha)),
                ),
            None => {
                let stops = [
                    theme.colors.toast_progress_stop_1,
                    theme.colors.toast_progress_stop_2,
                    theme.colors.toast_progress_stop_3,
                    theme.colors.toast_progress_stop_4,
                    theme.colors.toast_progress_stop_5,
                    theme.colors.toast_progress_stop_6,
                ];
                strip
                    .child(rainbow_layer(stops, effects.toast_progress_trail_alpha))
                    .child(
                        div()
                            .absolute()
                            .top(px(0.0))
                            .left(px(0.0))
                            .h(spacing.toast_progress_height)
                            .w(relative(remaining))
                            .child(rainbow_layer(stops, effects.toast_progress_bar_alpha)),
                    )
            }
        };
        toast = toast.child(strip);

        toast
    }
}

/// The toast container: bottom-right stack, oldest on top.
pub struct ToastStack<'a> {
    toasts: &'a [ToastData],
    language: crate::i18n::Language,
    on_close: Option<Rc<IndexAction>>,
    close_handles: Vec<FocusHandle>,
}

impl<'a> ToastStack<'a> {
    pub fn new(toasts: &'a [ToastData]) -> Self {
        Self {
            toasts,
            language: crate::i18n::Language::En,
            on_close: None,
            close_handles: Vec::new(),
        }
    }

    pub fn on_close(mut self, on_close: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }

    /// Focus handles for each toast's close button, in stack order
    /// (oldest first) — the library's close buttons are `<button>`s, so
    /// keyboard users tab to them.
    pub(crate) fn language(mut self, language: crate::i18n::Language) -> Self {
        self.language = language;
        self
    }
    pub fn close_handles(mut self, handles: &[FocusHandle]) -> Self {
        self.close_handles = handles.to_vec();
        self
    }

    /// Renders the stack from theme tokens only (nothing when empty). The
    /// host root should be `relative` so the stack positions against it.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let mut stack = div()
            .id(ElementId::Name("toast-stack".into()))
            .absolute()
            // The library's `margin-bottom: 1rem` rides every toast, the
            // last one included, so the stack clears the edge by offset +
            // gap; the flex gap stands in for the inter-toast margin.
            .bottom(spacing.toast_offset + spacing.toast_stack_gap)
            .right(spacing.toast_offset)
            .flex()
            .flex_col()
            .gap(spacing.toast_stack_gap);

        if !self.toasts.is_empty() {
            let on_close = self.on_close.clone();
            let close_handles = &self.close_handles;
            stack = stack.children(self.toasts.iter().enumerate().map(|(index, data)| {
                let mut toast = Toast::new(data);
                toast.language = self.language;
                if let Some(on_close) = on_close.clone() {
                    toast = toast.on_close(move |id, window, cx| on_close(id, window, cx));
                }
                if let Some(handle) = close_handles.get(index) {
                    toast = toast.close_handle(handle.clone());
                }
                toast.build(theme)
            }));
        }

        stack
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    #[cfg(target_os = "linux")]
    use crate::widgets::test_support::{
        assert_pixel_near, capture_widget, count_pixels_near, over, parse_hex, to_hex,
    };
    use crate::widgets::test_support::{point, redraw_window, simulate_key_press};
    use gpui::{IntoElement, Render, TestAppContext, VisualTestContext};
    #[cfg(target_os = "linux")]
    use gpui::{Size, px};
    use std::cell::RefCell;

    /// Host view: `relative` root (the documented contract) with one toast.
    struct ToastHost {
        theme: &'static Theme,
        data: ToastData,
        closes: Rc<RefCell<Vec<usize>>>,
        close_handle: Option<FocusHandle>,
    }

    impl Render for ToastHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let closes = Rc::clone(&self.closes);
            let data = &self.data;
            let mut toast = Toast::new(data).on_close(move |id, _, _| closes.borrow_mut().push(id));
            if let Some(handle) = self.close_handle.clone() {
                toast = toast.close_handle(handle);
            }
            div()
                .size_full()
                .relative()
                .bg(gpui::rgb(0x2094f3))
                .child(toast.build(self.theme))
        }
    }

    #[cfg(target_os = "linux")]
    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(400.0),
            height: px(300.0),
        }
    }

    #[cfg(target_os = "linux")]
    fn toast_host(theme: &'static Theme, data: ToastData) -> ToastHost {
        ToastHost {
            theme,
            data,
            closes: Rc::new(RefCell::new(Vec::new())),
            close_handle: None,
        }
    }

    /// Every kind paints `--background` (the old UI maps toastify's light
    /// theme to the app tokens) and leads with its kind-colored icon, in
    /// both themes.
    #[cfg(target_os = "linux")]
    #[test]
    fn every_kind_paints_background_with_its_kind_icon() {
        let kinds = [
            (ToastKind::Success, "success"),
            (ToastKind::Error, "destructive"),
            (ToastKind::Info, "info"),
            (ToastKind::Warning, "warning"),
        ];
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            for (kind, name) in kinds {
                let img = capture_widget(
                    move |_, app| {
                        app.new(|_| {
                            let data = ToastData::new(7, kind, "Saved");
                            toast_host(theme, data)
                        })
                    },
                    window_size(),
                );
                // Padding area (8,8) is the toast background.
                assert_pixel_near(
                    &img,
                    8,
                    8,
                    parse_hex(&to_hex(theme.colors.background)),
                    3,
                    &format!("{name} toast background in dark={dark}"),
                );
                // The 22px icon area carries the kind color.
                let accent = match kind {
                    ToastKind::Success => theme.colors.success,
                    ToastKind::Error => theme.colors.destructive,
                    ToastKind::Info => theme.colors.toast_info,
                    ToastKind::Warning => theme.colors.toast_warning,
                    _ => unreachable!(),
                };
                assert!(
                    count_pixels_near(&img, parse_hex(&to_hex(accent)), 3) >= 100,
                    "{name} toast icon must paint its kind color in dark={dark}"
                );
            }
        }
    }

    /// `Normal` toasts paint `--background` and carry the rainbow
    /// progress strip (react-toastify's default-type bar rule).
    #[cfg(target_os = "linux")]
    #[test]
    fn normal_toast_paints_background_and_rainbow_strip() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|_| {
                        let data = ToastData::new(1, ToastKind::Normal, "Done");
                        toast_host(theme, data)
                    })
                },
                window_size(),
            );
            assert_pixel_near(
                &img,
                8,
                8,
                parse_hex(&to_hex(theme.colors.background)),
                3,
                &format!("normal toast background in dark={dark}"),
            );
            // The bar covers the full width (remaining = 1.0): at x=2 the
            // first segment (64px wide) interpolates stop 1 → stop 2 at
            // t = 2/64, composited bar-over-trail over the background
            // (0.2 + 0.7·0.8 = 0.76 effective alpha).
            let stops = [
                theme.colors.toast_progress_stop_1,
                theme.colors.toast_progress_stop_2,
                theme.colors.toast_progress_stop_3,
                theme.colors.toast_progress_stop_4,
                theme.colors.toast_progress_stop_5,
                theme.colors.toast_progress_stop_6,
            ];
            let lerp = |a: Rgba, b: Rgba, t: f32| Rgba {
                r: a.r + (b.r - a.r) * t,
                g: a.g + (b.g - a.g) * t,
                b: a.b + (b.b - a.b) * t,
                a: 1.0,
            };
            let rainbow = lerp(stops[0], stops[1], 2.0 / 64.0);
            let trail = theme.effects.toast_progress_trail_alpha;
            let bar = theme.effects.toast_progress_bar_alpha;
            let expected = over(
                theme.colors.background,
                Rgba {
                    r: rainbow.r,
                    g: rainbow.g,
                    b: rainbow.b,
                    a: trail + bar * (1.0 - trail),
                },
            );
            assert_pixel_near(
                &img,
                2,
                61,
                parse_hex(&to_hex(expected)),
                6,
                &format!("rainbow bar in dark={dark}"),
            );
        }
    }

    /// The progress strip on a colored kind: with `remaining = 0.5` the
    /// left half carries bar-over-trail and the right half the trail —
    /// both the kind color over `--background`.
    #[cfg(target_os = "linux")]
    #[test]
    fn progress_strip_paints_bar_and_trail() {
        let theme = Theme::light();
        let img = capture_widget(
            |_, app| {
                app.new(|_| {
                    let data = ToastData::new(3, ToastKind::Error, "Failed").with_remaining(0.5);
                    toast_host(theme, data)
                })
            },
            window_size(),
        );
        // Toast: 320 wide, min-height 64 (title-only content is shorter),
        // progress strip = bottom 5px = y 59..64.
        let base = theme.colors.background;
        let kind = theme.colors.destructive;
        let trail = theme.effects.toast_progress_trail_alpha;
        let bar = theme.effects.toast_progress_bar_alpha;
        let composite = |alpha: f32| {
            over(
                base,
                Rgba {
                    r: kind.r,
                    g: kind.g,
                    b: kind.b,
                    a: alpha,
                },
            )
        };
        // Left half: bar over trail over base.
        let effective = composite(bar + trail * (1.0 - bar));
        assert_pixel_near(&img, 40, 61, parse_hex(&to_hex(effective)), 4, "bar half");
        // Right half: trail over base only.
        assert_pixel_near(
            &img,
            280,
            61,
            parse_hex(&to_hex(composite(trail))),
            4,
            "trail half",
        );
        // Far from the toast (and its shadow bleed — gpui paints the
        // shadow past the border box) the page is intact.
        assert_pixel_near(&img, 390, 290, parse_hex("#2094f3"), 2, "page intact");
    }

    #[gpui::test]
    async fn clicking_the_toast_or_its_close_button_closes(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| {
            let data = ToastData::new(9, ToastKind::Success, "Copied");
            ToastHost {
                theme: Theme::light(),
                data,
                closes: Rc::new(RefCell::new(Vec::new())),
                close_handle: None,
            }
        });
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Click the toast body (in the gap between icon and text, away
        // from the close button).
        cx.simulate_click(point(40.0, 40.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .closes
                .borrow()
                .clone())
                .unwrap(),
            vec![9],
            "clicking the toast must close it"
        );

        // Click the close button (inset 6 top/right, 14×16 → box
        // x 300..314, y 6..22; (306,13) is inside): its own handler
        // fires and gpui bubbles the click to the toast's handler — two
        // closes by the same id (idempotent for real hosts, which remove
        // by id).
        cx.simulate_click(point(306.0, 13.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .closes
                .borrow()
                .clone())
                .unwrap(),
            vec![9, 9, 9],
            "close button click fires its own and the bubbled toast handler"
        );
    }

    /// The close button is focusable (the library's is a `<button>`):
    /// Enter on it closes.
    #[gpui::test]
    async fn focused_close_button_closes_on_enter(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| {
            let data = ToastData::new(9, ToastKind::Success, "Copied");
            ToastHost {
                theme: Theme::light(),
                data,
                closes: Rc::new(RefCell::new(Vec::new())),
                close_handle: Some(cx.focus_handle()),
            }
        });
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).close_handle.clone())
            .unwrap()
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        // The close button registers its keyboard listener while focused
        // at paint time — repaint before dispatching the key.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);

        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .closes
                .borrow()
                .clone())
                .unwrap(),
            vec![9],
            "Enter on the focused close button must close it — gpui's keyboard-activated click fires on the focused element only (no bubbling), a single close matching react-toastify's stopPropagation semantics"
        );
    }

    #[cfg(target_os = "linux")]
    struct StackHost {
        theme: &'static Theme,
        toasts: Vec<ToastData>,
    }

    #[cfg(target_os = "linux")]
    impl Render for StackHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .bg(gpui::rgb(0x2094f3))
                .child(ToastStack::new(&self.toasts).build(self.theme))
        }
    }

    /// The stack sits bottom-right clearing the edge offset plus the
    /// per-toast margin-bottom (16 + 16): in a 400×300 window the 320×64
    /// toast occupies x 64..384, y 204..268.
    #[cfg(target_os = "linux")]
    #[test]
    fn toast_stack_sits_bottom_right_with_edge_offset() {
        let theme = Theme::light();
        let img = capture_widget(
            move |_, app| {
                app.new(|_| StackHost {
                    theme,
                    toasts: vec![ToastData::new(1, ToastKind::Success, "One")],
                })
            },
            window_size(),
        );
        // (104,250): inside the toast, in the gap between icon and text —
        // the toast background.
        assert_pixel_near(
            &img,
            104,
            250,
            parse_hex(&to_hex(theme.colors.background)),
            3,
            "toast in stack",
        );
        assert_pixel_near(&img, 2, 2, parse_hex("#2094f3"), 2, "page top-left");
        assert_pixel_near(&img, 390, 290, parse_hex("#2094f3"), 2, "page beside stack");
    }
}
