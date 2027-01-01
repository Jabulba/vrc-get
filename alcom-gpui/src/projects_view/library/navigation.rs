// SPDX-License-Identifier: MPL-2.0

//! Native tab order follows paint order, including when the toolbar wraps.
//! GPUI dispatches Enter, Space and accessibility clicks to the same listener.
use super::*;
use gpui::{App, KeyDownEvent, Role};

// GPUI's div scroll areas don't reveal focus automatically. Ask the focused
// element for its painted bounds, then let each enclosing scroll area expose
// the target. The action only runs on navigation, so manual scrolling sticks.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(no_json)]
struct RevealFocus(Cell<Option<gpui::Bounds<Pixels>>>);

pub(super) trait Control {
    fn control(self, label: impl Into<SharedString>, c: Palette) -> Self;
    fn alert(self, message: impl Into<SharedString>) -> Self;
    fn static_text(self, text: impl Into<SharedString>) -> Self;
    fn unavailable(self, lang: Language) -> Self;
    fn keyboard_outline(self, color: gpui::Rgba) -> Self;
    fn reveal_on_tab(self) -> Self;
    fn scroll_controls(self, handle: &ScrollHandle) -> Self;
    fn focus_scope(self, focus: &FocusHandle) -> Self;
}

impl Control for Stateful<Div> {
    fn control(self, label: impl Into<SharedString>, c: Palette) -> Self {
        self.reveal_on_tab()
            .role(Role::Button)
            .aria_label(label)
            .focusable()
            .tab_stop(true)
            .keyboard_outline(c.accent)
    }

    fn alert(self, message: impl Into<SharedString>) -> Self {
        self.role(Role::Alert)
            .aria_label(message)
            .a11y_synthetic_children(crate::widgets::live_region(
                gpui::accesskit::Live::Assertive,
            ))
    }

    fn static_text(self, text: impl Into<SharedString>) -> Self {
        // AccessKit reads a static label's name from its value.
        let text = text.into();
        self.role(Role::Label).aria_value(text.clone()).child(text)
    }

    fn keyboard_outline(self, color: gpui::Rgba) -> Self {
        // Inset keeps transparent controls legible and avoids changing layout.
        self.focus_visible(move |style| {
            style.shadow(vec![
                gpui::BoxShadow::new(px(0.), px(0.), color.into())
                    .spread_radius(px(2.))
                    .inset(),
            ])
        })
    }

    fn reveal_on_tab(self) -> Self {
        let target = Rc::new(Cell::new(None));
        let bounds = target.clone();
        self.child(
            gpui::canvas(move |rect, _, _| bounds.set(Some(rect)), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_action(move |action: &RevealFocus, _, cx| {
            if action.0.get().is_none() {
                action.0.set(target.get());
            }
            cx.propagate();
        })
    }

    fn scroll_controls(self, handle: &ScrollHandle) -> Self {
        let scroll = handle.clone();
        self.track_scroll(handle)
            .on_action(move |action: &RevealFocus, window, cx| {
                if let Some(mut target) = action.0.get() {
                    let viewport = scroll.bounds();
                    let mut offset = scroll.offset();
                    let delta = if target.top() < viewport.top() {
                        viewport.top() - target.top() + px(4.)
                    } else if target.bottom() > viewport.bottom() {
                        viewport.bottom() - target.bottom() - px(4.)
                    } else {
                        px(0.)
                    };
                    let next = (offset.y + delta).clamp(-scroll.max_offset().y, px(0.));
                    if next != offset.y {
                        target.origin.y += next - offset.y;
                        action.0.set(Some(target));
                        offset.y = next;
                        scroll.set_offset(offset);
                        window.refresh();
                    }
                }
                cx.propagate();
            })
    }

    fn unavailable(self, lang: Language) -> Self {
        self.tab_stop(false)
            .aria_description(lang.ui("common.unavailable"))
            .cursor_default()
    }

    fn focus_scope(self, focus: &FocusHandle) -> Self {
        let scope = focus.clone();
        self.track_focus(focus)
            .on_action(|_: &FocusSearch, _, cx| cx.stop_propagation())
            .on_action(|_: &RefreshProjects, _, cx| cx.stop_propagation())
            .on_key_down(move |event, window, cx| tab(event, Some(&scope), window, cx))
    }
}

pub(in crate::projects_view) fn workspace_key(
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    tab(event, None, window, cx);
}

fn tab(event: &KeyDownEvent, scope: Option<&FocusHandle>, window: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let mods = key.modifiers;
    if key.key != "tab" || mods.control || mods.platform || mods.alt || mods.function {
        return;
    }
    move_focus(scope, mods.shift, window, cx);
}

pub(super) fn move_focus(
    scope: Option<&FocusHandle>,
    backward: bool,
    window: &mut Window,
    cx: &mut App,
) {
    window.prevent_default();
    let advance = if backward {
        Window::focus_prev
    } else {
        Window::focus_next
    };
    advance(window, cx);

    // GPUI's tab order is window-wide. Skip the obscured workspace on wrap.
    // A busy dialog may have no enabled children, so stop after one circuit.
    if let Some(scope) = scope {
        let first = window.focused(cx);
        while !scope.contains_focused(window, cx) {
            advance(window, cx);
            if first.as_ref().is_none_or(|f| f.is_focused(window)) {
                scope.focus(window, cx);
                break;
            }
        }
    }
    if let Some(handle) = window.focused(cx) {
        handle.dispatch_action(&RevealFocus(Cell::new(None)), window, cx);
    }
    cx.stop_propagation();
}

#[derive(Default)]
pub(in crate::projects_view) struct Navigation {
    pub(super) sidebar_scroll: ScrollHandle,
    pub(super) dialog_scroll: ScrollHandle,
    pub(super) setup_scroll: ScrollHandle,
    root: Option<FocusHandle>,
    trigger: Option<gpui::WeakFocusHandle>,
    overlay: bool,
}

impl Navigation {
    pub(in crate::projects_view) fn root(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> FocusHandle {
        // Before the first click, key events would bypass the view's dispatch path.
        let root = self.root.get_or_insert_with(|| cx.focus_handle());
        if window.focused(cx).is_none() {
            root.focus(window, cx);
        }
        root.clone()
    }

    pub(in crate::projects_view) fn overlay(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Retain the original trigger across a menu opening a dialog. A removed
        // row or a change of screen must not keep that row's focus alive.
        if !open {
            if self.overlay
                && let Some(handle) = self.trigger.take().and_then(|f| f.upgrade())
                && handle.is_rendered(window)
            {
                handle.focus(window, cx);
            }
            self.trigger = window.focused(cx).map(|handle| handle.downgrade());
        }
        if !open && self.overlay {
            self.dialog_scroll.set_offset(Default::default());
        }
        self.overlay = open;
    }
}
