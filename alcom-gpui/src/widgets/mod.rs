/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The native workspace shares context menus, notifications and loading feedback.

use gpui::{App, BoxShadow, ParentElement, Styled, Window};

pub mod context_menu;
pub mod dropdown;
pub mod toast;

// GPUI exposes the AccessKit node here. The alert role alone doesn't send
// a live announcement, and descendants inherit the parent's priority.
pub(crate) fn live_region(
    priority: gpui::accesskit::Live,
) -> impl FnOnce(&mut gpui::A11ySubtreeBuilder<'_>) {
    move |tree| tree.parent_node().set_live(priority)
}

/// The callback shapes the kit's widgets share: every gpui listener call
/// hands the window and the app context; the kit's actions add the
/// activated item's index, the next open state, or nothing at all.
/// Widgets store them boxed or `Rc`-wrapped per field.
pub type WindowAction = dyn Fn(&mut Window, &mut App);
pub type IndexAction = dyn Fn(usize, &mut Window, &mut App);
pub type BoolAction = dyn Fn(bool, &mut Window, &mut App);

/// A `BoxShadow` from a [`crate::theme::metrics::ShadowGeom`] token with a
/// palette color at `alpha` (`shadow-<color>/<alpha>` in Tailwind terms).
pub(crate) fn tinted_shadow(
    geom: &crate::theme::metrics::ShadowGeom,
    color: gpui::Rgba,
    alpha: f32,
) -> BoxShadow {
    BoxShadow {
        color: color.opacity(alpha).into(),
        offset: geom.offset,
        blur_radius: geom.blur,
        spread_radius: geom.spread,
        inset: false,
    }
}

/// The fill of a form field: `bg-input/30` in dark mode, the card's white
/// in light mode. The old light face is `bg-transparent` over the card and
/// the browser clips the outer `shadow-xs` to the border-box, so the
/// rendered face is the card fill; gpui paints the shadow behind the div
/// and it shows through a transparent face, so the light fill must be
/// opaque to reproduce the clipped look.
pub(crate) fn field_background(theme: &crate::theme::Theme) -> gpui::Rgba {
    if theme.is_dark {
        theme
            .colors
            .input
            .opacity(theme.effects.input_dark_bg_alpha)
    } else {
        theme.colors.card
    }
}

#[cfg(test)]
pub(crate) mod test_support;

/// The suspense fallback card shared by the projects and settings lists:
/// the old `Loading` component — a 40px spinner over the 20px semibold
/// label, centered.
pub fn loading_card(theme: &crate::theme::Theme, message: &str) -> gpui::Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    gpui::div()
        .w_full()
        .p(spacing.sp_4)
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .overflow_hidden()
        .child(
            gpui::div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .h_full()
                .w_full()
                .gap(spacing.sp_4)
                .child(
                    gpui::div().w(gpui::px(40.0)).h(gpui::px(40.0)).child(
                        gpui::svg()
                            .data(&crate::projects::icons::svg_bytes(
                                crate::projects::icons::Icon::LoaderCircle,
                                colors.card_foreground,
                            ))
                            .text_color(colors.card_foreground)
                            .w_full()
                            .h_full(),
                    ),
                )
                .child(
                    gpui::div()
                        .text_size(theme.typography.xl)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        // The old UI's literal `text-gray-700`.
                        .text_color(colors.loading_text)
                        .child(message.to_string()),
                ),
        )
}
