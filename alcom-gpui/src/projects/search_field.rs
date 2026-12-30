/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The header's search input — the old UI's `SearchBox.tsx`: a `relative`
//! `h-9` box holding a transparent `rounded-md border-input` input face
//! (`pl-9`, 16px text) with the 13×14 `Search` icon absolutely placed at
//! `left-4 top-[calc(50%-7px)]`.
//!
//! The query text lives on the view ([`crate::projects_view::ProjectsView`],
//! which also implements the gpui input-handler trait so typing drives
//! [`set_search_query`](crate::projects_view::ProjectsView::set_search_query));
//! this module renders the field's resting state and wraps it in
//! [`FocusedFieldElement`], which registers that handler during paint.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::theme::Theme;
use crate::widgets::{field_background, tinted_shadow};
use gpui::prelude::*;
use gpui::{
    App, Bounds, DivFrameState, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, GlobalElementId, Hitbox, InspectorElementId, LayoutId,
    ParentElement, Pixels, Styled, Window, div, px, svg,
};

/// The search field: the old `w-max grow` header slot, so the field fills
/// the navbar's leftover width (basis zero, grow one — the same surplus a
/// `max-content` basis with a single growing item would take).
///
/// `navbar_slot` marks the old `HNavBarElementSlot` wrapping (projects
/// navbar, projects/index.tsx:253): the slot's `compact:h-9`
/// (layout.tsx:79-82) beats the box's own `compact:h-8` (SearchBox.tsx:34),
/// so a slotted field keeps 36px under compact; unslotted ones shrink to
/// `h-8`.
pub fn search_field(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    query: &str,
    focus_handle: &FocusHandle,
    navbar_slot: bool,
) -> gpui::Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let radii = &theme.radii;

    let placeholder: String = locales
        .t(language, "search:placeholder", &Values::new())
        .into_owned();

    // The old input face: light `bg-transparent` over the card (the card's
    // fill — gpui shows the shadow behind a transparent face), dark
    // `bg-input/30`, plus `shadow-xs`; `pl-9` (2.25rem) for the icon, the
    // border in the input color; the value (or the placeholder while empty)
    // renders at 16px in the inherited primary — Tailwind v4's preflight
    // gives inputs `color: inherit` and the navbar text is primary.
    let text = if query.is_empty() {
        placeholder
    } else {
        query.to_string()
    };
    let click_focus = focus_handle.clone();
    let input_face = div()
        .id("alcom-projects-search")
        .track_focus(focus_handle)
        .on_click(move |_event, window, cx| {
            click_focus.focus(window, cx);
        })
        .rounded(radii.md)
        .border(spacing.h_px)
        .border_color(colors.input)
        .pl(px(36.0))
        .h_full()
        .w_full()
        .flex()
        .items_center()
        .text_size(theme.typography.base)
        .text_color(colors.primary)
        .bg(field_background(theme))
        .shadow(vec![tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        .child(text);
    // The old container `h-9 compact:h-8` (SearchBox.tsx:34); inside an
    // `HNavBarElementSlot` the slot's `compact:h-9` (layout.tsx:79-82)
    // wins, so a slotted field stays 36px under compact.
    let field_h = if theme.compact && !navbar_slot {
        spacing.h_8
    } else {
        spacing.h_9
    };
    // The old `absolute! left-4 top-[calc(50%-7px)]` icon: 16px from the
    // left, centered on the field minus half its 14px height (36px field:
    // 18 − 7 = 11; 32px compact field: 16 − 7 = 9).
    let icon_h = px(14.0);
    let icon_top = field_h / 2.0 - icon_h / 2.0;
    let icon = div()
        .absolute()
        .left(spacing.sp_4)
        .top(icon_top)
        .w(px(13.0))
        .h(icon_h)
        .child(
            svg()
                .data(&svg_bytes(Icon::Search, colors.primary))
                .text_color(colors.primary)
                .w_full()
                .h_full(),
        );

    div()
        .relative()
        .flex()
        .gap(spacing.sp_2)
        .flex_1()
        .h(field_h)
        // The base floor: the flex item may shrink below content width.
        .min_w(px(0.0))
        .child(input_face)
        .child(icon)
}

/// Wraps a focused field's resting-state element so the host view's
/// [`EntityInputHandler`] registers during *paint*: [`Window::handle_input`]
/// is only legal in the paint phase (debug-asserted), while a view's
/// `render` runs earlier (prepaint). Layout, prepaint, and paint all
/// delegate to the inner element; the wrapper only adds the input
/// registration. The search field wraps its resting-state [`div`]; the
/// project dialogs wrap their name inputs' built fields.
pub struct FocusedFieldElement<V: EntityInputHandler, E = gpui::Div> {
    focus_handle: FocusHandle,
    entity: Entity<V>,
    inner: E,
}

impl<V: EntityInputHandler, E> FocusedFieldElement<V, E> {
    /// `focus_handle` is the handle the field's div tracks (clicks focus
    /// it); `entity` backs the input handler; `inner` is the field's
    /// resting-state element.
    pub fn new(focus_handle: FocusHandle, entity: Entity<V>, inner: E) -> Self {
        Self {
            focus_handle,
            entity,
            inner,
        }
    }
}

impl<V: EntityInputHandler, E> Element for FocusedFieldElement<V, E>
where
    E: Element<RequestLayoutState = DivFrameState, PrepaintState = Option<Hitbox>>,
{
    type RequestLayoutState = DivFrameState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.inner)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, DivFrameState) {
        Element::request_layout(&mut self.inner, id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut DivFrameState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        Element::prepaint(
            &mut self.inner,
            id,
            inspector_id,
            bounds,
            request_layout,
            window,
            cx,
        )
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut DivFrameState,
        prepaint: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(
            &self.focus_handle,
            ElementInputHandler::new(bounds, self.entity.clone()),
            cx,
        );
        Element::paint(
            &mut self.inner,
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        )
    }
}
