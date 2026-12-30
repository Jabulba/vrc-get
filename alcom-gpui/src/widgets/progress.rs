/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The progress indicator — mirrors `vrc-get-gui/components/ui/progress.tsx`
//! (radix `Progress`: a `bg-secondary` track with a `bg-primary` indicator).
//!
//! The indicator width is a fraction of the track (gpui `relative` lengths),
//! so the widget is resolution-independent. The old UI's progress bar has no
//! keyboard behavior (radix renders `role="progressbar"`); the kit sets the
//! same role and stays non-interactive.

use gpui::prelude::*;
use gpui::{Div, ElementId, Role, Stateful, div, relative};

use crate::theme::Theme;

/// A hand-built progress indicator.
pub struct Progress {
    id: ElementId,
    /// The raw value; the indicator fills `value / max` (the old
    /// component: `((value || 0) / (max || 100)) * 100`).
    value: f64,
    /// The denominator — the old component's `max` prop (default 100.0,
    /// which keeps percentage semantics).
    max: f64,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            max: 100.0,
        }
    }

    /// Sets the raw value — the indicator fills `value / max`, clamped to
    /// 0–100% at render (the old component clamps with `Math.min(100, …)`;
    /// a NaN value counts as 0, like its `value || 0`).
    pub fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }

    /// Sets the denominator (the old component's `max` prop). `100.0` is
    /// the default; a non-positive or NaN `max` falls back to `100.0`.
    pub fn max(mut self, max: f64) -> Self {
        self.max = if max > 0.0 { max } else { 100.0 };
        self
    }

    /// Renders the indicator from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let colors = &theme.colors;
        let value = if self.value.is_nan() { 0.0 } else { self.value };
        let fraction = (value / self.max).clamp(0.0, 1.0) as f32;

        div()
            .id(self.id)
            .role(Role::ProgressIndicator)
            .w_full()
            .h(theme.spacing.h_4)
            .rounded(theme.radii.full)
            .bg(colors.secondary)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .rounded(theme.radii.full)
                    .bg(colors.primary)
                    .w(relative(fraction)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{assert_pixel_near, capture_widget, parse_hex};
    use gpui::{AppContext, IntoElement, Render, Size, Window, px};

    struct ProgressHost {
        theme: &'static Theme,
        value: f64,
        max: f64,
    }

    impl Render for ProgressHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                div()
                    .absolute()
                    .top(px(20.0))
                    .left(px(0.0))
                    .w(px(200.0))
                    .child(
                        Progress::new("host-progress")
                            .value(self.value)
                            .max(self.max)
                            .build(self.theme),
                    ),
            )
        }
    }

    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(240.0),
            height: px(80.0),
        }
    }

    /// The 200px-wide track sits at y 20..36; the indicator covers the left
    /// `value`% of it. Half-filled: left half primary, right half secondary.
    #[cfg(target_os = "linux")]
    #[test]
    fn half_filled_progress_paints_both_track_tokens_in_both_themes() {
        for (dark, primary_hex, secondary_hex) in
            [(false, "#303036", "#f4f4f5"), (true, "#d5d5dd", "#2f2f32")]
        {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|_| ProgressHost {
                        theme,
                        value: 50.0,
                        max: 100.0,
                    })
                },
                window_size(),
            );
            // y = 28 is the track's middle; x = 50 lands in the indicator,
            // x = 150 in the remaining track.
            assert_pixel_near(
                &img,
                50,
                28,
                parse_hex(primary_hex),
                2,
                &format!("indicator in dark={dark}"),
            );
            assert_pixel_near(
                &img,
                150,
                28,
                parse_hex(secondary_hex),
                2,
                &format!("track in dark={dark}"),
            );
        }
    }

    /// Endpoints clamp: 0 paints no indicator, 100 (and beyond) paint none
    /// of the track.
    #[cfg(target_os = "linux")]
    #[test]
    fn progress_endpoints_clamp() {
        for (dark, value, left_hex, right_hex) in [
            (false, 0.0, "#f4f4f5", "#f4f4f5"),
            (false, 100.0, "#303036", "#303036"),
            (true, 0.0, "#2f2f32", "#2f2f32"),
            (true, 150.0, "#d5d5dd", "#d5d5dd"),
        ] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|_| ProgressHost {
                        theme,
                        value,
                        max: 100.0,
                    })
                },
                window_size(),
            );
            assert_pixel_near(
                &img,
                50,
                28,
                parse_hex(left_hex),
                2,
                &format!("value {value} left half in dark={dark}"),
            );
            assert_pixel_near(
                &img,
                150,
                28,
                parse_hex(right_hex),
                2,
                &format!("value {value} right half in dark={dark}"),
            );
        }
    }

    /// `max` drives the fraction: 100 out of 200 is half-filled — the
    /// old component's byte-count call sites pass `value` + `max`.
    #[cfg(target_os = "linux")]
    #[test]
    fn value_over_max_fills_the_fraction() {
        for (dark, primary_hex, secondary_hex) in
            [(false, "#303036", "#f4f4f5"), (true, "#d5d5dd", "#2f2f32")]
        {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|_| ProgressHost {
                        theme,
                        value: 100.0,
                        max: 200.0,
                    })
                },
                window_size(),
            );
            // y = 28 is the track's middle; x = 50 lands in the indicator,
            // x = 150 in the remaining track.
            assert_pixel_near(
                &img,
                50,
                28,
                parse_hex(primary_hex),
                2,
                &format!("indicator in dark={dark}"),
            );
            assert_pixel_near(
                &img,
                150,
                28,
                parse_hex(secondary_hex),
                2,
                &format!("track in dark={dark}"),
            );
        }
    }
}
