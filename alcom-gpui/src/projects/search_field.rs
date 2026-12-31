/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! GPUI text input registration shared by search and editable fields.

use gpui::{
    App, Bounds, DivFrameState, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, GlobalElementId, Hitbox, InspectorElementId, LayoutId, Pixels,
    Window,
};
/// Wraps a focused field's resting-state element so the host view's
/// [`EntityInputHandler`] registers during *paint*: [`Window::handle_input`]
/// is only legal in the paint phase (debug-asserted), while a view's
/// `render` runs earlier (prepaint). Layout, prepaint, and paint all
/// delegate to the inner element; the wrapper only adds the input
/// registration. The search field wraps its resting-state a div; the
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

    // The wrapper is the element GPUI visits when building the AccessKit tree.
    fn a11y_role(&self) -> Option<gpui::Role> {
        self.inner.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.inner.write_a11y_info(node);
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
