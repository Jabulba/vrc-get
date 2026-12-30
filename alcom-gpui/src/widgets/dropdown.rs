/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The dropdown widget — mirrors the old UI's radix `DropdownMenu`
//! (`components/ui/dropdown-menu.tsx`): a trigger button and, when open, a
//! floating menu panel (`min-w-[8rem]`, `rounded-md`, `border`,
//! `bg-popover`, `p-1`, `text-sm`, `shadow-md`, `sideOffset` 4px) with
//! items (`rounded-sm`, `px-2`, `py-1.5`, `text-sm`, `gap-2`) that highlight
//! with `focus:bg-accent focus:text-accent-foreground`, destructive items in
//! `--destructive` with a `focus:bg-destructive/10` (light) / `/20` (dark)
//! highlight, and disabled items at `opacity-50`.
//!
//! Keyboard parity (radix menu): the trigger opens on ArrowDown and keeps
//! focus; while open, radix's content first/last keys move focus into the
//! menu (ArrowDown/PageUp/Home → first enabled item, ArrowUp/PageDown/End
//! → last), Up/Down move between enabled items (wrapping), Home/End jump
//! to the ends, Enter/Space activate the focused item through gpui's
//! native keyboard click, and Escape closes. Picking or Escape returns
//! focus to the trigger (radix's `onCloseAutoFocus`).
//!
//! Dismissal (radix's `DismissableLayer`): a pointer-down outside the open
//! panel runs the same close-and-restore action as Escape, and the panel
//! occludes the content behind it. Two old-UI panel properties have no
//! reachable gpui counterpart and stay deviations: the open/close
//! animations (the kit renders states, not transitions), and
//! `max-h-(--radix-dropdown-menu-content-available-height)` +
//! `overflow-y-auto` (the available height is a floating-ui computation;
//! a panel taller than the window clips at the window edge instead of
//! scrolling).
//!
//! The menu panel and item rendering are shared with [`crate::widgets::
//! context_menu`] via [`menu_panel`]/[`MenuItem`].
//!
//! # Composition guide: anchor modes and primitives
//!
//! [`Dropdown`] covers the plain trigger-plus-menu shape. Hosts whose
//! trigger or menu layout does not fit it compose the menu machinery
//! from this module's pub(crate) primitives. The GLOSSARY's three
//! *anchor modes* — forced by whether the panel renders in the
//! trigger's subtree or a separate overlay pass — are:
//!
//! - **inline-local**: the panel renders inside the trigger's own
//!   `relative` wrapper and positions against it — [`anchored_menu_below`]
//!   (Local positioning from the wrapper's origin) over [`menu_panel`] +
//!   [`menu_callbacks`], with [`trigger_keydown`] / [`trigger_key_action`]
//!   on the trigger. Consumers: the kit select (`form`: flat over
//!   [`menu_panel`] + [`menu_callbacks`]; grouped over its own group
//!   renderer + [`menu_callbacks`] — the create wizard rides that
//!   constructor), and the projects navbar's create cluster.
//! - **probe-window**: the menu renders in a separate overlay pass (the
//!   screen's menu list), out of the trigger's subtree — the trigger's
//!   per-pass probe records window-space bounds and the click copies
//!   them into the menu's open state, which
//!   [`crate::widgets::context_menu::ContextMenu::open_below`] anchors
//!   the panel to. Consumer: manage's menu triggers (`MenuProbe`
//!   in `manage::render`).
//! - **pointer**: the panel opens at the cursor —
//!   [`crate::widgets::context_menu::ContextMenu::position_from_event`].
//!   Consumers: the projects row menus, the packages split-chevron
//!   menu, and the packages row menu.
//!
//! The primitives — [`menu_panel`] / [`menu_panel_sized`] (panel + items,
//! shared with [`crate::widgets::context_menu`]), [`menu_callbacks`]
//! (pick/escape close + focus restore), [`nav_disabled_mask`] (the
//! keyboard-nav disabled mask), [`trigger_keydown`] — stay pub(crate)
//! and frozen: four real adapter groups (the dropdown trigger, the kit
//! select, the context menu, and the hand-built hosts above) combine
//! them at their current visibility.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Div, ElementId, FocusHandle, Pixels, Rgba, Role, SharedString, Stateful, Window, div,
    point, px,
};

use crate::projects::icons::{Icon, svg_bytes_with_width};
use crate::theme::Theme;
use crate::widgets::button::{Button, ButtonSize, ButtonVariant};
use crate::widgets::{BoolAction, IndexAction, WindowAction, field_background, tinted_shadow};

/// One menu entry, shared by the dropdown and context menus.
pub struct MenuItem {
    label: SharedString,
    icon: Option<Icon>,
    separator_before: bool,
    destructive: bool,
    disabled: bool,
    /// `Some(checked)`: the leading checkbox visual of the old sticky menu
    /// items (the log-level menu); the row's own click toggles it.
    checked: Option<bool>,
    /// The label's explicit color (the old items' `text-warning` /
    /// `text-destructive` / `text-info` classes); `None` inherits.
    label_color: Option<Rgba>,
    /// The old `onSelect`'s `e.preventDefault()`: picking the item keeps
    /// the menu open (sticky items).
    keep_open: bool,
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
            label_color: None,
            keep_open: false,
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
    /// menu items): the box mirrors `form.rs`'s checkbox.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// The label's color override (the old item text classes).
    pub fn label_color(mut self, color: Rgba) -> Self {
        self.label_color = Some(color);
        self
    }

    /// The old `onSelect`'s `e.preventDefault()`: picking the item keeps
    /// the menu open and the focus on it.
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
}

/// Renders the floating menu panel (`DropdownMenuContent` + its items).
///
/// `on_pick(index, …)` runs when an item activates (click, Enter, Space):
/// the caller decides whether the menu closes afterwards. `on_escape`
/// also serves the radix `DismissableLayer`: a pointer-down outside the
/// panel runs the same action, and the panel occludes the content behind
/// it.
pub(crate) fn menu_panel(
    name: &SharedString,
    items: &[MenuItem],
    item_handles: &[FocusHandle],
    on_pick: Rc<IndexAction>,
    on_escape: Option<Rc<WindowAction>>,
    theme: &Theme,
) -> Stateful<Div> {
    menu_panel_sized(name, items, item_handles, on_pick, on_escape, theme, None)
}

/// [`menu_panel`] with an explicit panel width — the old radix `Select`
/// content width-matches its trigger; dropdown menus pass `None`
/// (content-sized with the `min-w-[8rem]` floor).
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
            if event.keystroke.key.as_str() == "escape" {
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
    let nav_disabled = nav_disabled_mask(items, item_handles);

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
            let handles: Vec<FocusHandle> = item_handles.to_vec();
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
        let mut label = div()
            .when(item.icon.is_some(), |d| d.min_w_0())
            .child(gpui::StyledText::new(item.label.clone()));
        if let Some(color) = item.label_color {
            label = label.text_color(color);
        }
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
            // The old sticky items' `e.preventDefault()`: picking keeps the
            // menu open and the focus on the item.
            if items[index].keep_open {
                return;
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

/// Anchors a menu below its trigger: Local positioning from the wrapper's
/// origin (already the trigger's bottom edge — the flex wrapper lays that
/// box out right below the trigger), offset by the token
/// `menu_side_offset` (radix's `sideOffset`).
pub(crate) fn anchored_menu_below(menu: impl IntoElement, offset: Pixels) -> impl IntoElement {
    gpui::deferred(
        gpui::anchored()
            .position_mode(gpui::AnchoredPositionMode::Local)
            .position(point(px(0.0), offset))
            .anchor(gpui::Anchor::TopLeft)
            .child(menu),
    )
}

/// Element-id namespace for the dropdown family: the trigger owns
/// [`TRIGGER_ID_INDEX`], the floating menu panel [`MENU_ID_INDEX`], and
/// menu items start at [`MENU_ITEM_ID_BASE`] — the gaps keep the three
/// namespaces from colliding under the widget's shared name. Index 1 is
/// unused. The select family reuses the whole layout: the select
/// trigger takes [`TRIGGER_ID_INDEX`], and the grouped select's menu
/// panel and items take [`MENU_ID_INDEX`] / [`MENU_ITEM_ID_BASE`].
pub(crate) const TRIGGER_ID_INDEX: usize = 0;
pub(crate) const MENU_ID_INDEX: usize = 2;
pub(crate) const MENU_ITEM_ID_BASE: usize = 10;

/// What a menu trigger should do about a keypress — the key
/// interpretation [`Dropdown`]'s trigger and the select trigger share.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriggerKeyAction {
    /// Escape while open: close the menu.
    Close,
    /// An opening key (see [`trigger_key_action`]) while closed: open.
    Open,
    /// A first-item jump key while open (ArrowDown/PageUp/Home).
    First,
    /// A last-item jump key while open (ArrowUp/PageDown/End).
    Last,
    /// Anything else.
    None,
}

/// Maps `key` to the trigger action for the menu's current `open` state.
/// `opens_on` lists the keys that open a closed menu — the dropdown
/// trigger opens on ArrowDown alone; the select trigger also on
/// Enter/Space. While open, Escape closes and the first/last keys jump
/// focus (Radix's menu-trigger behavior).
pub(crate) fn trigger_key_action(key: &str, open: bool, opens_on: &[&str]) -> TriggerKeyAction {
    if open {
        if key == "escape" {
            TriggerKeyAction::Close
        } else if matches!(key, "down" | "pageup" | "home") {
            TriggerKeyAction::First
        } else if matches!(key, "up" | "pagedown" | "end") {
            TriggerKeyAction::Last
        } else {
            TriggerKeyAction::None
        }
    } else if opens_on.contains(&key) {
        TriggerKeyAction::Open
    } else {
        TriggerKeyAction::None
    }
}

/// The menu trigger's keydown handler — radix's trigger keys, shared by
/// [`Dropdown::build`]'s trigger and hosts that render their own trigger
/// next to a [`menu_panel`] (the projects navbar's create-cluster
/// chevron). The dropdown trigger opens on ArrowDown alone. `open` is the
/// frame's open-state snapshot; `nav_disabled` must satisfy
/// [`nav_disabled_mask`]'s contract, and the first/last jumps focus
/// `item_handles[target]` when the pool covers it.
pub(crate) fn trigger_keydown(
    open: bool,
    nav_disabled: Vec<bool>,
    item_handles: Vec<FocusHandle>,
    on_open_change: Option<Rc<BoolAction>>,
) -> impl Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event: &gpui::KeyDownEvent, window, cx| {
        let action = trigger_key_action(event.keystroke.key.as_str(), open, &["down"]);
        let len = nav_disabled.len();
        match action {
            TriggerKeyAction::Close => {
                if let Some(on_open_change) = &on_open_change {
                    on_open_change(false, window, cx);
                }
            }
            TriggerKeyAction::Open => {
                if let Some(on_open_change) = &on_open_change {
                    on_open_change(true, window, cx);
                }
            }
            TriggerKeyAction::First | TriggerKeyAction::Last => {
                let target = if action == TriggerKeyAction::First {
                    enabled_index(&nav_disabled, 0, len, 1)
                } else {
                    enabled_index(&nav_disabled, len.saturating_sub(1), len, -1)
                };
                if let Some(target) = target
                    && let Some(handle) = item_handles.get(target)
                {
                    handle.focus(window, cx);
                }
            }
            TriggerKeyAction::None => {}
        }
    }
}

/// A hand-built dropdown: a button trigger plus the floating menu panel.
///
/// The host owns one [`FocusHandle`] per item (and optionally for the
/// trigger) so focus survives across frames. Opening and closing are
/// host-controlled through [`Dropdown::on_open_change`]; the trigger
/// toggles, selecting an item closes (radix behavior; sticky items built
/// with [`MenuItem::keep_open`] stay open).
pub struct Dropdown<'a> {
    name: SharedString,
    label: SharedString,
    size: ButtonSize,
    trigger_variant: ButtonVariant,
    /// The trigger's horizontal padding override: the old navbars put
    /// `p-3` on the trigger button, which tailwind-merge lets beat the
    /// base `px-4`.
    trigger_padding: Option<Pixels>,
    /// The old UI wraps the trigger in `HNavBarButton` (navbar compact
    /// compensation): the trigger keeps its normal height under compact.
    trigger_navbar: bool,
    items: Vec<MenuItem>,
    item_handles: &'a [FocusHandle],
    open: bool,
    trigger_handle: Option<FocusHandle>,
    on_open_change: Option<Rc<BoolAction>>,
}

impl<'a> Dropdown<'a> {
    /// `name` namespaces the element ids of the trigger and the menu.
    pub fn new(
        name: impl Into<SharedString>,
        label: impl Into<SharedString>,
        items: Vec<MenuItem>,
        item_handles: &'a [FocusHandle],
    ) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            size: ButtonSize::default(),
            trigger_variant: ButtonVariant::Secondary,
            trigger_padding: None,
            trigger_navbar: false,
            items,
            item_handles,
            open: false,
            trigger_handle: None,
            on_open_change: None,
        }
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn trigger_variant(mut self, variant: ButtonVariant) -> Self {
        self.trigger_variant = variant;
        self
    }

    /// The trigger's horizontal padding override (the old
    /// `HNavBarButton className="p-3"`).
    pub fn trigger_padding(mut self, padding: Pixels) -> Self {
        self.trigger_padding = Some(padding);
        self
    }

    /// Marks the trigger as the old UI's `HNavBarButton`
    /// (components/layout.tsx:84-95): navbar triggers opt out of the
    /// compact height shrink.
    pub fn trigger_navbar(mut self) -> Self {
        self.trigger_navbar = true;
        self
    }

    /// The handle the trigger tracks (the menu items' handles come from
    /// [`Dropdown::new`]).
    pub fn trigger_handle(mut self, handle: &FocusHandle) -> Self {
        self.trigger_handle = Some(handle.clone());
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on_open_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open_change = Some(Rc::new(on_open_change));
        self
    }

    /// Renders the dropdown from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let open = self.open;
        let items = Rc::new(self.items);
        let items_menu = Rc::clone(&items);
        let (on_pick, on_escape) =
            menu_callbacks(items, &self.on_open_change, self.trigger_handle.clone());
        let on_open_change_click = self.on_open_change.clone();

        // Trigger: a standard button; clicking toggles the menu.
        let mut trigger = Button::new(
            ElementId::named_usize(self.name.clone(), TRIGGER_ID_INDEX),
            self.label.clone(),
        )
        .size(self.size)
        .variant(self.trigger_variant);
        if self.trigger_navbar {
            trigger = trigger.navbar();
        }
        if let Some(padding) = self.trigger_padding {
            trigger = trigger.px(padding, padding);
        }
        if let Some(trigger_handle) = &self.trigger_handle {
            trigger = trigger.focus_handle(trigger_handle);
        }
        trigger = trigger.on_click(move |_: &gpui::ClickEvent, window, cx| {
            if let Some(on_open_change) = &on_open_change_click {
                on_open_change(!open, window, cx);
            }
        });
        // `on_key_down` is a stateful-element listener; the built trigger
        // is a `Stateful<Div>`, so the trigger's own keys attach there.
        // Radix: ArrowDown on the closed trigger opens the menu (focus
        // stays on it); while open, the content's first/last keys move
        // focus into the menu; Escape closes — the trigger keeps focus
        // while the menu is open, so it handles its own Escape.
        let nav_disabled = nav_disabled_mask(&items_menu, self.item_handles);
        let key_handles: Vec<FocusHandle> = self.item_handles.to_vec();
        let on_open_change_key = self.on_open_change.clone();
        let trigger_element = trigger.build(theme).on_key_down(trigger_keydown(
            open,
            nav_disabled,
            key_handles,
            on_open_change_key,
        ));

        let mut wrapper = div()
            .id(ElementId::Name(self.name.clone()))
            .relative()
            .child(trigger_element);

        if open {
            let menu = menu_panel(
                &self.name,
                &items_menu,
                self.item_handles,
                on_pick,
                on_escape,
                theme,
            );

            // `sideOffset = 4` below the trigger.
            wrapper = wrapper.child(anchored_menu_below(menu, spacing.menu_side_offset));
        }

        wrapper
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{
        assert_pixel_near, capture_widget, parse_hex, point, redraw_window, simulate_key_press,
    };
    use gpui::{IntoElement, Render, Size, TestAppContext, VisualTestContext, px};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Host view: one dropdown over the page background. `open` is driven
    /// by the widget's `on_open_change` through the entity handle (the
    /// real host loop), and item picks are recorded in a cell.
    struct DropdownHost {
        theme: &'static Theme,
        open: bool,
        handles: Vec<FocusHandle>,
        trigger_handle: FocusHandle,
        picked: Rc<RefCell<Vec<usize>>>,
    }

    impl DropdownHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                open: false,
                handles: (0..3).map(|_| cx.focus_handle()).collect(),
                trigger_handle: cx.focus_handle(),
                picked: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Render for DropdownHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let picked = Rc::clone(&self.picked);
            let picked_second = Rc::clone(&self.picked);
            let entity = cx.entity();
            let handles = self.handles.clone();
            let trigger_handle = self.trigger_handle.clone();
            let items = vec![
                MenuItem::new("First").on_select(move |_, _| picked.borrow_mut().push(0)),
                MenuItem::new("Second").on_select(move |_, _| picked_second.borrow_mut().push(1)),
                MenuItem::new("Third").disabled(),
            ];
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                Dropdown::new("host-dropdown", "Pick", items, &handles)
                    .open(self.open)
                    .trigger_handle(&trigger_handle)
                    .on_open_change(move |open, _, cx| {
                        cx.update_entity(&entity, move |host, _| host.open = open);
                    })
                    .build(self.theme),
            )
        }
    }

    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(240.0),
            height: px(200.0),
        }
    }

    /// Open: the trigger paints `--secondary` and the menu panel paints
    /// `--popover` with a `--border` edge, `sideOffset` below the trigger.
    #[cfg(target_os = "linux")]
    #[test]
    fn open_dropdown_paints_trigger_and_menu_tokens_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|cx| {
                        let mut host = DropdownHost::new(theme, cx);
                        host.open = true;
                        host
                    })
                },
                window_size(),
            );
            // The trigger is h-9 (36px) at the origin: its interior is the
            // secondary token.
            assert_pixel_near(
                &img,
                4,
                18,
                parse_hex(if dark { "#2f2f32" } else { "#f4f4f5" }),
                2,
                &format!("trigger background in dark={dark}"),
            );
            // The menu sits 4px below the trigger (y 40+); (2, 55) is in
            // the panel's padding band below the rounded-corner square
            // (radii.md = 10px): the popover token.
            assert_pixel_near(
                &img,
                2,
                55,
                parse_hex(if dark { "#1e1e24" } else { "#ffffff" }),
                2,
                &format!("menu background in dark={dark}"),
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closed_dropdown_renders_only_the_trigger() {
        let img = capture_widget(
            |_, app| app.new(|cx| DropdownHost::new(Theme::light(), cx)),
            window_size(),
        );
        // Below the trigger: page color, no menu.
        assert_pixel_near(&img, 2, 44, parse_hex("#2094f3"), 2, "no menu when closed");
    }

    #[gpui::test]
    async fn trigger_toggles_menu_and_items_activate(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| DropdownHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Clicking the trigger (h-9 at the origin) opens the menu.
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "trigger click must open the menu"
        );

        // The menu now paints below the trigger (y 40+); clicking its
        // first row runs the item action and closes the menu.
        cx.simulate_click(point(20.0, 55.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "selecting an item must close the menu"
        );
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .picked
                .borrow()
                .clone())
                .unwrap(),
            vec![0],
            "the picked item's action must run"
        );

        // Escape also closes (the menu's keydown handler).
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[0].clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "escape must close the menu"
        );
    }

    #[gpui::test]
    async fn arrow_keys_move_focus_between_enabled_items(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| DropdownHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();

        // Focus the first item, then Down: the disabled third item is
        // skipped, so Down from item 0 lands on item 1.
        let handle0 = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[0].clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle0, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        // Focused handle is now item 1 (verified by activating: Enter on
        // the focused item runs its action and closes).
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .picked
                .borrow()
                .clone())
                .unwrap(),
            vec![1],
            "Down from item 0 must land on item 1"
        );

        // Down from item 1 wraps past the disabled item 2 to item 0.
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        let handle1 = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[1].clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle1, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let focused_item0 = cx.update(|window, _| handle0.is_focused(window));
        assert!(
            focused_item0,
            "Down from item 1 must wrap past disabled item 2 to item 0"
        );
    }

    /// Radix trigger keys: ArrowDown on the closed trigger opens the
    /// menu (focus stays on it); while open, the content first/last keys
    /// jump focus to the first/last enabled item.
    #[gpui::test]
    async fn trigger_keys_open_and_jump_to_first_last_item(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| DropdownHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Focus the trigger; ArrowDown opens the menu, focus stays.
        let trigger_handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).trigger_handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&trigger_handle, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "ArrowDown on the closed trigger must open the menu"
        );
        assert!(
            cx.update(|window, _| trigger_handle.is_focused(window)),
            "opening must keep focus on the trigger"
        );

        // ArrowUp while open jumps to the last enabled item (item 1;
        // the third item is disabled).
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "up", &mut cx);
        cx.run_until_parked();
        let handle1 = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[1].clone())
            .unwrap();
        assert!(
            cx.update(|window, _| handle1.is_focused(window)),
            "ArrowUp on the open trigger must focus the last enabled item"
        );

        // Back on the trigger, ArrowDown jumps to the first enabled
        // item (item 0).
        cx.update(|window, app| {
            window.focus(&trigger_handle, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let handle0 = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[0].clone())
            .unwrap();
        assert!(
            cx.update(|window, _| handle0.is_focused(window)),
            "ArrowDown on the open trigger must focus the first enabled item"
        );
    }

    /// Host for the short-pool regression: four items (a disabled section
    /// label first) against a two-entry handle pool — the manage filter
    /// menu's contract violation, scaled down.
    struct ShortPoolHost {
        theme: &'static Theme,
        open: bool,
        handles: Vec<FocusHandle>,
        trigger_handle: FocusHandle,
        picked: Rc<RefCell<Vec<usize>>>,
    }

    impl ShortPoolHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                open: false,
                handles: (0..2).map(|_| cx.focus_handle()).collect(),
                trigger_handle: cx.focus_handle(),
                picked: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Render for ShortPoolHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let picked_first = Rc::clone(&self.picked);
            let picked_second = Rc::clone(&self.picked);
            let picked_third = Rc::clone(&self.picked);
            let entity = cx.entity();
            let handles = self.handles.clone();
            let trigger_handle = self.trigger_handle.clone();
            let items = vec![
                MenuItem::new("Section").disabled(),
                MenuItem::new("First").on_select(move |_, _| picked_first.borrow_mut().push(1)),
                MenuItem::new("Second").on_select(move |_, _| picked_second.borrow_mut().push(2)),
                MenuItem::new("Third").on_select(move |_, _| picked_third.borrow_mut().push(3)),
            ];
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                Dropdown::new("short-pool", "Pick", items, &handles)
                    .open(self.open)
                    .trigger_handle(&trigger_handle)
                    .on_open_change(move |open, _, cx| {
                        cx.update_entity(&entity, move |host, _| host.open = open);
                    })
                    .build(self.theme),
            )
        }
    }

    /// The P1 regression — a handle pool shorter than the item list (the
    /// manage filter menu's two handle-less section labels): the panel
    /// renders and stays interactive instead of panicking at the pool
    /// index. The handle-less rows still click; keyboard navigation
    /// skips them.
    #[gpui::test]
    async fn short_handle_pool_degrades_instead_of_panicking(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| ShortPoolHost::new(Theme::light(), cx));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        // Opening the menu renders the four rows against the two-entry
        // pool — the old code indexed the pool by item index and panicked
        // at index 2 here.
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "the trigger must open the short-pool menu"
        );

        // Navigation skips the handle-less rows: from item 1 (the last
        // pool-covered item), Down wraps past the disabled label and the
        // handle-less rows and finds no target — focus stays put.
        let handle1 = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[1].clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle1, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        assert!(
            cx.update(|window, _| handle1.is_focused(window)),
            "navigation must skip handle-less rows without panicking"
        );

        // Enter activates the focused row (item 1) and closes.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .picked
                .borrow()
                .clone())
                .unwrap(),
            vec![1],
            "the focused row must activate"
        );

        // Reopen and click the handle-less overflow row (index 2): the
        // click runs even without a pool entry. Rows are py-1.5 plus the
        // 14px text line; the panel starts at y=40 (trigger h-9 + 4px
        // sideOffset) with 1px border + 4px padding — row 2's interior
        // covers y=119 for any row height in [26, 37].
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_click(point(20.0, 119.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .picked
                .borrow()
                .clone())
                .unwrap(),
            vec![1, 2],
            "the handle-less overflow row must still click"
        );
    }

    /// The radix `DismissableLayer`: a pointer-down outside the open
    /// panel closes the menu exactly like Escape does, and the trigger
    /// still toggles the menu back open afterwards.
    #[gpui::test]
    async fn outside_pointer_down_dismisses_the_menu(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| DropdownHost::new(Theme::light(), cx));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "the trigger must open the menu"
        );

        // The 240×200 window's far corner — outside the panel (three rows
        // below the 36px trigger).
        cx.simulate_click(point(220.0, 180.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "an outside pointer-down must dismiss the menu"
        );

        // The trigger toggles the dismissed menu back open (the dismiss
        // does not wedge the snapshot toggle).
        cx.simulate_click(point(10.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "the trigger must reopen the dismissed menu"
        );
    }
}
