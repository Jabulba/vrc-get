/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Menu items, keyboard navigation and panel rendering for context menus.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Div, ElementId, FocusHandle, Pixels, Role, SharedString, Stateful, Window, div, px,
};

use crate::projects::icons::{Icon, svg_bytes_with_width};
use crate::theme::Theme;
use crate::widgets::{BoolAction, IndexAction, WindowAction, field_background, tinted_shadow};

/// One menu entry, shared by the dropdown and context menus.
pub struct MenuItem {
    pub(crate) label: SharedString,
    icon: Option<Icon>,
    separator_before: bool,
    destructive: bool,
    disabled: bool,
    /// `Some(checked)`: the leading checkbox visual of the old sticky menu
    /// items (the log-level menu); the row's own click toggles it.
    checked: Option<bool>,
    pub(crate) on_select: Option<Box<WindowAction>>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            separator_before: false,
            destructive: false,
            disabled: false,
            checked: None,
            on_select: None,
        }
    }

    pub(crate) fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn separator_before(mut self) -> Self {
        self.separator_before = true;
        self
    }

    /// `data-[variant=destructive]`: destructive text and highlight.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// `data-[disabled]:opacity-50 data-[disabled]:pointer-events-none`:
    /// skipped by keyboard navigation, inert to clicks.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Test-only: the `data-disabled` gate, pinned by the row-menu
    /// disable-rules matrix test.
    #[cfg(test)]
    pub(crate) fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn on_select(mut self, on_select: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Box::new(on_select));
        self
    }

    /// The leading 16px checkbox visual of a sticky item (the old log-level
    /// menu items): the menu displays the current selection.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
}

/// Preserve the active item when the host redraws an open menu. On entry
/// (or after a change disables that item), start at the first enabled action.
pub(crate) fn focus_menu(
    items: &[MenuItem],
    handles: &mut Vec<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) {
    handles.resize_with(items.len(), || cx.focus_handle());
    let mut enabled = handles
        .iter()
        .zip(items)
        .filter_map(|(h, item)| (!item.disabled).then_some(h));
    if let Some(first) = enabled.next()
        && !first.is_focused(window)
        && !enabled.any(|h| h.is_focused(window))
    {
        first.focus(window, cx);
    }
}

pub(crate) fn menu_panel_sized(
    name: &SharedString,
    items: &[MenuItem],
    item_handles: &[FocusHandle],
    on_pick: Rc<IndexAction>,
    on_escape: Option<Rc<WindowAction>>,
    theme: &Theme,
    panel_width: Option<Pixels>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let effects = &theme.effects;
    let radii = &theme.radii;

    let mut menu = div()
        .id(ElementId::named_usize(name.clone(), MENU_ID_INDEX))
        .role(Role::Menu)
        .flex()
        .flex_col()
        .min_w(spacing.min_w_8rem)
        .rounded(theme.radii.md)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.popover)
        .p(spacing.sp_1)
        .text_size(theme.typography.sm)
        .text_color(colors.popover_foreground)
        .shadow(vec![tinted_shadow(
            &theme.shadows.md,
            colors.derived_default_shadow,
            1.0,
        )]);
    if let Some(panel_width) = panel_width {
        menu = menu.w(panel_width);
    }

    // Escape closes; keydown bubbles from the focused item up to the menu.
    // The same action serves the radix `DismissableLayer`: a pointer-down
    // outside the panel closes the menu like Escape does, and the panel
    // occludes the content behind it (the portalled content blocks the
    // page).
    if let Some(on_escape) = on_escape {
        let on_dismiss = on_escape.clone();
        menu = menu.on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "escape" | "tab") {
                cx.stop_propagation();
                on_escape(window, cx);
            }
        });
        menu = menu
            .occlude()
            .on_mouse_down_out(move |_, window, cx| on_dismiss(window, cx));
    }

    // The keyboard-navigation mask: disabled items and items the handle
    // pool does not cover are skipped by the arrow keys (a short pool
    // degrades to click-only rows instead of panicking at the pool
    // index — the manage filter menu's contract violation).
    let nav_disabled = Rc::new(nav_disabled_mask(items, item_handles));
    let handles = Rc::new(item_handles.to_vec());

    if items.iter().any(|item| item.icon.is_some()) {
        menu = menu.rounded(px(12.)).p(px(5.)).shadow_lg();
    }
    for (index, item) in items.iter().enumerate() {
        if index != 0 && item.separator_before {
            menu = menu.child(div().h_px().my(px(4.)).bg(colors.border));
        }
        let mut row = div()
            .id(ElementId::named_usize(
                name.clone(),
                MENU_ITEM_ID_BASE + index,
            ))
            .role(Role::MenuItem)
            .aria_label(item.label.clone())
            .when_some(item.checked, |d, checked| d.aria_toggled(checked.into()))
            .flex()
            .items_center()
            .gap(spacing.sp_2)
            .rounded(theme.radii.sm)
            .px(spacing.sp_2)
            .py(spacing.sp_1_5)
            .text_size(theme.typography.sm)
            // The old items are `cursor-default` (dropdown-menu.tsx).
            .cursor_default();
        if item.checked.is_some() {
            // The old sticky item: `DropdownMenuItem p-0` wrapping a
            // `p-2 gap-2` label — 8px on every side.
            row = row.py(spacing.sp_2);
        }

        // `focus:bg-accent focus:text-accent-foreground` — radix highlights
        // on keyboard focus; mouse hover highlights too (hover moves focus
        // in radix menus). Destructive items keep their text color and get
        // the destructive tint (`/10` light, `/20` dark).
        if item.destructive {
            let highlight = colors.derived_menu_destructive_focus;
            row = row
                .text_color(colors.destructive)
                .hover(|style| style.bg(highlight))
                .focus(|style| style.bg(highlight));
        } else {
            row = row
                .hover(|style| style.bg(colors.accent).text_color(colors.accent_foreground))
                .focus(|style| style.bg(colors.accent).text_color(colors.accent_foreground));
        }

        if let Some(icon) = item.icon {
            let ink = if item.destructive {
                colors.destructive
            } else {
                colors.popover_foreground
            };
            row = row
                .cursor_pointer()
                .gap(px(11.))
                .rounded(px(7.))
                .min_h(px(if theme.compact { 30. } else { 34. }))
                .px(px(11.))
                .child(
                    gpui::svg()
                        .data(&svg_bytes_with_width(icon, ink, 1.7))
                        .size(px(16.))
                        .flex_shrink_0()
                        .text_color(ink),
                );
        }
        if item.disabled {
            row = row.opacity(effects.disabled_opacity).cursor_not_allowed();
        } else {
            // The click runs even when the handle pool does not cover the
            // row (the degradation above); only the focus tracking needs
            // the pool entry.
            if item.icon.is_some() {
                let pick = on_pick.clone();
                row = row.on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        pick(index, w, cx);
                        cx.stop_propagation();
                    }
                });
            }
            let on_pick_item = on_pick.clone();
            row = row.on_click(move |_, window, cx| {
                on_pick_item(index, window, cx);
            });
            if let Some(handle) = item_handles.get(index) {
                row = row.track_focus(handle);
            }

            // Arrow-key navigation across navigable items (radix wraps).
            let handles = handles.clone();
            let nav_disabled = nav_disabled.clone();
            let len = items.len();
            row = row.on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "home" || key == "end" {
                    let target = if key == "home" {
                        enabled_index(&nav_disabled, 0, len, 1)
                    } else {
                        enabled_index(&nav_disabled, len - 1, len, -1)
                    };
                    if let Some(target) = target
                        && let Some(handle) = handles.get(target)
                    {
                        handle.focus(window, cx);
                    }
                    return;
                }
                let direction: i32 = match key {
                    "up" | "left" => -1,
                    "down" | "right" => 1,
                    _ => return,
                };
                if let Some(target) = step_enabled(&nav_disabled, index, direction, len)
                    && let Some(handle) = handles.get(target)
                {
                    handle.focus(window, cx);
                }
            });
        }

        if let Some(checked) = item.checked {
            let mut checkbox = div()
                .flex()
                .items_center()
                .justify_center()
                .size(spacing.size_4)
                .flex_shrink_0()
                .rounded(radii.checkbox)
                .border(spacing.h_px)
                .border_color(colors.primary)
                .shadow(vec![tinted_shadow(
                    &theme.shadows.xs,
                    colors.derived_shadow_xs,
                    1.0,
                )])
                .bg(if checked {
                    colors.primary
                } else {
                    field_background(theme)
                });
            if checked {
                checkbox = checkbox.child(
                    div()
                        .text_size(spacing.size_3_5)
                        .text_color(colors.primary_foreground)
                        .child(gpui::StyledText::new("✓")),
                );
            }
            row = row.child(checkbox);
        }
        let label = div()
            .when(item.icon.is_some(), |d| d.min_w_0())
            .child(gpui::StyledText::new(item.label.clone()));
        menu = menu.child(row.child(label));
    }

    menu
}

/// The nearest enabled index at or after `from` (wrapping in `step`
/// direction as a fallback), or `None` when every item is disabled.
pub(crate) fn enabled_index(
    disabled: &[bool],
    from: usize,
    len: usize,
    step: i32,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if !disabled[from] {
        return Some(from);
    }
    step_enabled(disabled, from, step, len)
}

/// Walks `len` steps from `from` in `direction`, wrapping, and returns the
/// first enabled index found (excluding `from` itself).
pub(crate) fn step_enabled(
    disabled: &[bool],
    from: usize,
    direction: i32,
    len: usize,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    for offset in 1..=len {
        let candidate = if direction >= 0 {
            (from + offset) % len
        } else {
            (from + len - offset) % len
        };
        if !disabled[candidate] {
            return Some(candidate);
        }
    }
    None
}

/// The keyboard-navigation disabled mask: an item is skipped when it is
/// disabled OR the caller's handle pool does not cover its index. The
/// second case degrades a short pool — the contract violation that
/// panicked the manage filter menu (items indexed past the pool) — to
/// click-only rows instead of a panic: the row still renders and clicks,
/// it just cannot take keyboard focus.
pub(crate) fn nav_disabled_mask(items: &[MenuItem], item_handles: &[FocusHandle]) -> Vec<bool> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| item.disabled || item_handles.get(index).is_none())
        .collect()
}

/// Builds the two shared menu callbacks: picking an item runs its action,
/// closes the menu, and restores focus to `restore` (radix's
/// `onCloseAutoFocus` → trigger); Escape closes the same way. The context
/// menu passes no restore handle (its trigger region belongs to the host).
pub(crate) fn menu_callbacks(
    items: Rc<Vec<MenuItem>>,
    on_open_change: &Option<Rc<BoolAction>>,
    restore: Option<FocusHandle>,
) -> (Rc<IndexAction>, Option<Rc<WindowAction>>) {
    let on_open_change_pick = on_open_change.clone();
    let restore_pick = restore.clone();
    let on_pick: Rc<IndexAction> =
        Rc::new(move |index: usize, window: &mut Window, cx: &mut App| {
            if let Some(action) = &items[index].on_select {
                action(window, cx);
            }
            if let Some(on_open_change) = &on_open_change_pick {
                on_open_change(false, window, cx);
            }
            if let Some(restore) = &restore_pick {
                restore.focus(window, cx);
            }
        });
    let on_open_change_escape = on_open_change.clone();
    let on_escape: Option<Rc<WindowAction>> =
        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(on_open_change) = &on_open_change_escape {
                on_open_change(false, window, cx);
            }
            if let Some(restore) = &restore {
                restore.focus(window, cx);
            }
        }));
    (on_pick, on_escape)
}

pub(crate) const MENU_ID_INDEX: usize = 2;
pub(crate) const MENU_ITEM_ID_BASE: usize = 10;
