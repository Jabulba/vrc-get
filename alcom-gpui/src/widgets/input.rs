/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The text input — mirrors the old UI's `components/ui/input.tsx`:
//! `h-9 w-full min-w-0 rounded-md border border-input bg-transparent
//! px-3 py-1 text-sm shadow-xs` (the base `text-base` collapses to
//! `md:text-sm` at every capture size), `placeholder:text-muted-foreground`,
//! `disabled:opacity-50 disabled:pointer-events-none disabled:cursor-not-allowed`,
//! `dark:bg-input/30`, and `focus-visible:border-ring focus-visible:ring-[3px]
//! ring-ring/50` — the same focus treatment as the button and checkbox.
//!
//! [`Input::build`] renders the field's resting state; the editing itself
//! goes through the host view's [`gpui::EntityInputHandler`] registered by
//! [`crate::projects::search_field::FocusedFieldElement`], which wraps the
//! built div and hooks the focus handle up during paint. The caret and
//! selection highlighting have no gpui equivalent for a bare input face
//! (residual: the old UI shows a caret; baseline captures hide it).

use gpui::prelude::*;
use gpui::{Div, ElementId, FocusHandle, SharedString, Stateful, StyledText, div, px};

use crate::theme::Theme;
use crate::widgets::{field_background, focus_ring, tinted_shadow};

/// A hand-built text input. The host owns the text (the value renders
/// read-only here); pass the handle the field tracks with
/// [`Input::focus_handle`] and let the host's input handler drive edits.
pub struct Input {
    name: SharedString,
    value: SharedString,
    placeholder: Option<SharedString>,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
}

impl Input {
    /// `name` namespaces the element id; `value` is the current text (the
    /// placeholder shows while it is empty).
    pub fn new(name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            placeholder: None,
            disabled: false,
            focus_handle: None,
        }
    }

    /// The `placeholder:text-muted-foreground` text shown while the value
    /// is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// `disabled:opacity-50 disabled:pointer-events-none disabled:cursor-not-allowed`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The handle the field's div tracks (clicks focus it; the host's
    /// input handler registers against it during paint).
    pub fn focus_handle(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    /// Renders the resting state from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let effects = &theme.effects;

        // While the value is empty the placeholder shows, in the muted
        // foreground color.
        let (text, is_placeholder) = if self.value.is_empty() {
            let has_placeholder = self.placeholder.is_some();
            (self.placeholder.unwrap_or_default(), has_placeholder)
        } else {
            (self.value.clone(), false)
        };

        // The light card fill (old `bg-transparent` over the card) /
        // `dark:bg-input/30`.
        let background = field_background(theme);

        let mut element = div()
            .id(ElementId::Name(self.name.clone()))
            // `h-9` … `compact:h-8` (input.tsx:11).
            .h(if theme.compact {
                spacing.h_8
            } else {
                spacing.h_9
            })
            .w_full()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .px(spacing.sp_3)
            .rounded(radii.md)
            .border(spacing.h_px)
            .border_color(colors.input)
            .bg(background)
            .text_size(theme.typography.sm)
            .text_color(if is_placeholder {
                colors.muted_foreground
            } else {
                colors.foreground
            })
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )])
            .child(StyledText::new(text));

        if self.disabled {
            element = element
                .opacity(effects.disabled_opacity)
                .cursor_not_allowed();
        } else if let Some(handle) = &self.focus_handle {
            let click_focus = handle.clone();
            element = element.on_click(move |_event, window, cx| {
                click_focus.focus(window, cx);
            });
            element = element.track_focus(handle).focus_visible(|style| {
                style.border_color(colors.ring).shadow(vec![focus_ring(
                    colors.derived_focus_ring,
                    spacing.ring_width,
                )])
            });
        }

        element
    }
}
