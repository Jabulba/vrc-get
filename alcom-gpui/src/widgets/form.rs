/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Settings-form parts, mirroring the old UI's shadcn/radix components:
//!
//! - [`Label`] — `components/ui/label.tsx`: `flex items-center gap-2
//!   text-sm font-medium` (+ `opacity-50` when disabled). `leading-none`
//!   has no gpui equivalent (residual).
//! - [`Checkbox`] — `components/ui/checkbox.tsx`: `size-4
//!   rounded-[4px] border border-primary shadow-xs`, checked
//!   `bg-primary` with a `size-3.5` `✓` in `--primary-foreground`,
//!   unchecked dark `bg-input/30`, `focus-visible:border-ring
//!   focus-visible:ring-[3px] ring-ring/50`, `disabled:opacity-50`.
//!   Radix parity: role `CheckBox`, click toggles, Enter/Space activate
//!   through gpui's native keyboard click.
//! - [`RadioItem`] — `components/ui/radio-group.tsx`: `size-4
//!   rounded-full border border-primary shadow-xs`, dark `bg-input/30`;
//!   the selected state centers a `size-2` `--primary` dot (the old
//!   `CircleIcon fill-primary`). Role `RadioButton`; click/Enter/Space
//!   select. The radio-group semantics (one pick among rows) belong to
//!   the host.
//! - [`Separator`] — `components/ui/separator.tsx`: `bg-border`,
//!   horizontal `h-px w-full`, `shrink-0`.
//! - [`Card`] — `components/ui/card.tsx`: `rounded-xl border bg-card
//!   text-card-foreground shadow-xs` (no root padding — the old Card puts
//!   padding on its header/content sections; hosts pass [`Card::padding`]).
//! - [`Select`] — `components/ui/select.tsx`: the trigger is
//!   `h-9 w-full min-w-[12.5rem] rounded-md border border-input
//!   bg-transparent px-3 py-2 text-sm justify-between gap-2 shadow-xs`
//!   with `focus-visible:border-ring focus-visible:ring-[3px]
//!   ring-ring/50`, `disabled:opacity-50`, `dark:bg-input/30
//!   dark:hover:bg-input/50`; the trigger height follows [`SelectSize`]
//!   and the root `data-compact` attribute (default `h-9` /
//!   `compact:h-8`); the open panel is the shared menu
//!   (`rounded-md border bg-popover text-popover-foreground shadow-md`,
//!   items as in the dropdown). Radix parity: trigger opens on
//!   Enter/Space/ArrowDown (ArrowDown while open moves focus onto the
//!   first option), items navigate with arrows, selecting fires
//!   `on_change(index)` and closes; Escape closes and returns focus to
//!   the trigger. [`Select::new_grouped`] deepens the widget to the
//!   create wizard's rich fork: [`SelectGroup`]/[`SelectItem`] menus
//!   (group labels, separators, the selected item's Check indicator),
//!   the trigger's value parts (multi-run, per-run-colored labels),
//!   placeholder mode (the muted value), and the ChevronDown trigger
//!   icon (`size-4 opacity-50`).
//! - `Input` (`components/ui/input.tsx`) is deliberately NOT in the kit:
//!   an editable text field needs gpui's entity-level text-input
//!   integration (IME, cursor, selection), which is #012+ screen work —
//!   the old settings screen's disabled value displays and the
//!   environment-variable editor (inside its `ReorderableList`) both ride
//!   on it. The styling tokens it needs (`h-9`, `rounded-md`,
//!   `border-input`, `bg-transparent`, `px-3 py-2`, `text-sm`,
//!   `shadow-xs`, `disabled:opacity-50`) all exist in the palette and
//!   metrics already.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, KeyDownEvent, Rgba, Role,
    SharedString, Stateful, StyledText, Window, div, px, svg,
};

use crate::projects::icons::{Icon, svg_bytes};
use crate::theme::Theme;
use crate::theme::metrics::Spacing;
use crate::widgets::dropdown::{
    MENU_ID_INDEX, MENU_ITEM_ID_BASE, MenuItem, TRIGGER_ID_INDEX, TriggerKeyAction,
    anchored_menu_below, enabled_index, menu_callbacks, menu_panel, step_enabled,
    trigger_key_action,
};
use crate::widgets::{
    BoolAction, IndexAction, WindowAction, field_background, focus_ring, tinted_shadow,
};

/// A form label — `text-sm font-medium`, optional disabled state.
pub struct Label {
    text: SharedString,
    disabled: bool,
}

impl Label {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Renders the label from theme tokens only.
    pub fn build(self, theme: &Theme) -> Div {
        let mut label = div()
            .flex()
            .items_center()
            .gap(theme.spacing.sp_2)
            .text_size(theme.typography.sm)
            .font_weight(FontWeight::MEDIUM);
        if self.disabled {
            label = label.opacity(theme.effects.disabled_opacity);
        }
        label.child(StyledText::new(self.text))
    }
}

/// A change handler that also receives the click's modifiers (the row
/// checkbox reads Shift for the range selection).
type ModifiersAction = dyn Fn(bool, gpui::Modifiers, &mut Window, &mut App);

/// A checkbox — `size-4 rounded-[4px] border-primary` with a `✓` glyph
/// when checked. gpui has no glyph/icon system, so the check mark is the
/// `✓` character at `size-3.5` in `--primary-foreground` (same color the
/// old UI's icon inherits via `text-current`).
pub struct Checkbox {
    name: SharedString,
    checked: bool,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
    on_change: Option<Rc<BoolAction>>,
    on_change_modifiers: Option<Rc<ModifiersAction>>,
}

impl Checkbox {
    /// `name` namespaces the element id.
    pub fn new(name: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            name: name.into(),
            checked,
            disabled: false,
            focus_handle: None,
            on_change: None,
            on_change_modifiers: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The handle the checkbox tracks; keyboard activation needs it.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Called with the NEW checked state on toggle (click, Enter, Space).
    pub fn on_change(mut self, on_change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Called with the NEW checked state and the click's modifiers on
    /// toggle (the row checkbox reads Shift for the range selection).
    pub fn on_change_with_modifiers(
        mut self,
        on_change: impl Fn(bool, gpui::Modifiers, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change_modifiers = Some(Rc::new(on_change));
        self
    }

    /// Renders the checkbox from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let colors = &theme.colors;
        let effects = &theme.effects;

        let mut element = div()
            .id(ElementId::Name(self.name.clone()))
            .role(Role::CheckBox)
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
            )]);

        // `data-[state=checked]:bg-primary` / `dark:bg-input/30`.
        let background = if self.checked {
            colors.primary
        } else {
            field_background(theme)
        };
        element = element.bg(background);

        if self.checked {
            element = element.child(
                div()
                    .text_size(spacing.size_3_5)
                    .text_color(colors.primary_foreground)
                    .child(StyledText::new("✓")),
            );
        }

        if self.disabled {
            element = element
                .opacity(effects.disabled_opacity)
                .cursor_not_allowed();
        } else {
            if let Some(on_change) = &self.on_change_modifiers {
                let on_change = on_change.clone();
                let checked = self.checked;
                element = element.on_click(move |event, window, cx| {
                    on_change(!checked, event.modifiers(), window, cx);
                });
            } else if let Some(on_change) = &self.on_change {
                let on_change = on_change.clone();
                let checked = self.checked;
                element = element.on_click(move |_, window, cx| {
                    on_change(!checked, window, cx);
                });
            }
            if let Some(handle) = &self.focus_handle {
                // `focus-visible:border-ring focus-visible:ring-[3px]
                // ring-ring/50`: gpui has no outline, so the ring is a
                // spread box shadow (same as the button).
                element = element.track_focus(handle).focus_visible(|style| {
                    style.border_color(colors.ring).shadow(vec![focus_ring(
                        colors.derived_focus_ring,
                        spacing.ring_width,
                    )])
                });
            }
        }

        element
    }
}

/// A radio item — `RadioGroupItem` from `components/ui/radio-group.tsx`:
/// `size-4 rounded-full border border-primary text-primary shadow-xs`,
/// dark `bg-input/30`; the selected state centers a `size-2` dot in
/// `--primary` (the old `CircleIcon fill-primary`). Radio-group semantics
/// (one pick among rows) belong to the host — the callback just reports
/// the click.
pub struct RadioItem {
    name: SharedString,
    selected: bool,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
    on_select: Option<Rc<WindowAction>>,
}

impl RadioItem {
    /// `name` namespaces the element id.
    pub fn new(name: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            name: name.into(),
            selected,
            disabled: false,
            focus_handle: None,
            on_select: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The handle the item tracks; keyboard activation needs it.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Called when the item is picked (click, Enter, Space).
    pub fn on_select(mut self, on_select: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(on_select));
        self
    }

    /// Renders the radio item from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let colors = &theme.colors;
        let effects = &theme.effects;

        let mut element = div()
            .id(ElementId::Name(self.name.clone()))
            .role(Role::RadioButton)
            .flex()
            .items_center()
            .justify_center()
            .size(spacing.size_4)
            .flex_shrink_0()
            .rounded(radii.full)
            .border(spacing.h_px)
            .border_color(colors.primary)
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )]);

        // The old item never fills: dark `bg-input/30`, light transparent.
        element = element.bg(field_background(theme));

        if self.selected {
            element = element.child(
                div()
                    .size(spacing.size_2)
                    .rounded(radii.full)
                    .bg(colors.primary),
            );
        }

        if self.disabled {
            element = element
                .opacity(effects.disabled_opacity)
                .cursor_not_allowed();
        } else {
            if let Some(on_select) = &self.on_select {
                let on_select = on_select.clone();
                element = element.on_click(move |_, window, cx| {
                    on_select(window, cx);
                });
            }
            if let Some(handle) = &self.focus_handle {
                element = element.track_focus(handle).focus_visible(|style| {
                    style.border_color(colors.ring).shadow(vec![focus_ring(
                        colors.derived_focus_ring,
                        spacing.ring_width,
                    )])
                });
            }
        }

        element
    }
}

/// A separator — `bg-border`; horizontal `h-px w-full`.
#[derive(Default)]
pub struct Separator {}

impl Separator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders the separator from theme tokens only.
    pub fn build(self, theme: &Theme) -> Div {
        div()
            .flex_shrink_0()
            .h(theme.spacing.h_px)
            .w_full()
            .bg(theme.colors.border)
    }
}

/// A card — `rounded-xl border bg-card text-card-foreground shadow-xs`.
pub struct Card {
    children: Vec<AnyElement>,
    padding: Option<gpui::Pixels>,
}

impl Card {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            padding: None,
        }
    }

    /// Root padding (the old UI puts `p-6 pt-0` on card sections; pass
    /// `theme.spacing.sp_6` for parity).
    pub fn padding(mut self, padding: gpui::Pixels) -> Self {
        self.padding = Some(padding);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// Renders the card from theme tokens only.
    pub fn build(self, theme: &Theme) -> Div {
        let mut card = div()
            .rounded(theme.radii.lg)
            .border(theme.spacing.h_px)
            .border_color(theme.colors.border)
            .bg(theme.colors.card)
            .text_color(theme.colors.card_foreground)
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                theme.colors.derived_shadow_xs,
                1.0,
            )])
            .flex()
            .flex_col();
        if let Some(padding) = self.padding {
            card = card.p(padding);
        }
        card.children(self.children)
    }
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

/// The select trigger sizes from `SelectTrigger`'s `size` prop
/// (`components/ui/select.tsx`). Under the old UI's root `data-compact`
/// attribute each size shrinks one step (`compact:h-8` for default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectSize {
    /// `default` — `h-9` (36px), `compact:h-8` (32px).
    #[default]
    Default,
}

/// One item of a grouped select menu — the old `SelectItem`.
pub struct SelectItem {
    /// The label's value parts — text and an optional per-run color
    /// (the old `UnityVersion` renders the version string plus the green
    /// `text-success` "Latest" badge as two runs).
    parts: Vec<(SharedString, Option<Rgba>)>,
    /// `data-[disabled]:pointer-events-none data-[disabled]:opacity-50`:
    /// skipped by keyboard navigation, inert to clicks.
    disabled: bool,
    /// The selection indicator (the trailing Check) shows on the item.
    selected: bool,
}

impl SelectItem {
    /// The item's value parts — the multi-run, per-run-colored label the
    /// menu item renders; the trigger's value is the selected item's
    /// parts (the old radix Select portals the label into the trigger),
    /// supplied through [`Select::value_parts`].
    pub fn new(parts: Vec<(SharedString, Option<Rgba>)>) -> Self {
        Self {
            parts,
            disabled: false,
            selected: false,
        }
    }

    /// `data-[disabled]:opacity-50 data-[disabled]:pointer-events-none`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Marks the item selected — the trailing Check indicator (the old
    /// `ItemIndicator`), the menu's selection mark.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

/// One group of a grouped select menu — the old `SelectGroup` +
/// `SelectLabel`; `label: None` is an ungrouped run (the Unity-version
/// and location menus), and a single ungrouped run is the flat case.
pub struct SelectGroup {
    /// The `SelectLabel` row's text.
    label: Option<SharedString>,
    /// The group's items, in menu order.
    items: Vec<SelectItem>,
}

impl SelectGroup {
    pub fn new(label: Option<SharedString>, items: Vec<SelectItem>) -> Self {
        Self { label, items }
    }
}

/// A select — trigger box plus the shared menu panel below it.
///
/// [`Select::new`] builds the flat case (plain labels, the shared menu
/// panel); [`Select::new_grouped`] builds the rich fork — group labels,
/// separators, value parts, placeholder mode, and the chevron — the
/// create wizard's three selects ride.
pub struct Select<'a> {
    name: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    size: SelectSize,
    disabled: bool,
    open: bool,
    trigger_handle: Option<FocusHandle>,
    item_handles: &'a [FocusHandle],
    on_change: Option<Rc<IndexAction>>,
    on_open_change: Option<Rc<BoolAction>>,
    /// The grouped constructor's menu groups; `None` is the flat case.
    groups: Option<Vec<SelectGroup>>,
    /// The grouped trigger's value parts (the trigger label).
    value_parts: Vec<(SharedString, Option<Rgba>)>,
    /// Placeholder mode: the trigger paints the value muted.
    placeholder: bool,
    /// The grouped trigger's ChevronDown icon (on by default for the
    /// grouped constructor; the flat select has no chevron).
    chevron: bool,
}

impl<'a> Select<'a> {
    /// `name` namespaces the element ids; `item_handles` needs one handle
    /// per option.
    pub fn new<T: Into<SharedString>>(
        name: impl Into<SharedString>,
        options: Vec<T>,
        selected: usize,
        item_handles: &'a [FocusHandle],
    ) -> Self {
        let selected = selected.min(options.len().saturating_sub(1));
        Self {
            name: name.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected,
            size: SelectSize::default(),
            disabled: false,
            open: false,
            trigger_handle: None,
            item_handles,
            on_change: None,
            on_open_change: None,
            groups: None,
            value_parts: Vec::new(),
            placeholder: false,
            chevron: false,
        }
    }

    /// The grouped constructor — the rich fork shape: `groups` render
    /// with their labels and separators, the items carry value parts and
    /// the selection indicator, and the trigger paints the
    /// [`Select::value_parts`] with the ChevronDown icon. `item_handles`
    /// needs one handle per item across all groups (the flat index).
    pub fn new_grouped(
        name: impl Into<SharedString>,
        groups: Vec<SelectGroup>,
        item_handles: &'a [FocusHandle],
    ) -> Self {
        Self {
            name: name.into(),
            options: Vec::new(),
            selected: 0,
            size: SelectSize::default(),
            disabled: false,
            open: false,
            trigger_handle: None,
            item_handles,
            on_change: None,
            on_open_change: None,
            groups: Some(groups),
            value_parts: Vec::new(),
            placeholder: false,
            chevron: true,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The trigger size — the old `SelectTrigger`'s `size` prop
    /// (`default`).
    pub fn size(mut self, size: SelectSize) -> Self {
        self.size = size;
        self
    }

    pub fn trigger_handle(mut self, handle: &FocusHandle) -> Self {
        self.trigger_handle = Some(handle.clone());
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Called with the option index on selection.
    pub fn on_change(mut self, on_change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    pub fn on_open_change(
        mut self,
        on_open_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open_change = Some(Rc::new(on_open_change));
        self
    }

    /// The trigger's value parts — the grouped select's trigger label:
    /// the multi-run, per-run-colored parts (the old radix Select
    /// portals the selected item's label into the trigger's value node,
    /// so the host passes the selected item's parts). The flat select
    /// ignores this (its value is the selected option's label).
    pub fn value_parts(mut self, parts: Vec<(SharedString, Option<Rgba>)>) -> Self {
        self.value_parts = parts;
        self
    }

    /// Placeholder mode — the trigger paints the value `muted-foreground`
    /// (the old `data-[placeholder]:text-muted-foreground`; the location
    /// select's current directory). The chevron paints `muted-foreground`
    /// in every mode independently (the trigger's svg descendant rule).
    /// Grouped selects only.
    pub fn placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// The trailing ChevronDown icon (`size-4 opacity-50`) — on by
    /// default for [`Select::new_grouped`] (radix's `SelectTrigger`
    /// always carries it); the flat select has no chevron.
    pub fn chevron(mut self, chevron: bool) -> Self {
        self.chevron = chevron;
        self
    }

    /// Renders the select from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        if let Some(groups) = &self.groups {
            return self.build_grouped(groups, theme);
        }
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let colors = &theme.colors;
        let effects = &theme.effects;

        let selected_label = self
            .options
            .get(self.selected)
            .cloned()
            .unwrap_or_else(SharedString::default);

        // Trigger: the old SelectTrigger box (not a Button variant).
        let mut trigger = div()
            .id(ElementId::named_usize(self.name.clone(), TRIGGER_ID_INDEX))
            .role(Role::ComboBox)
            .flex()
            .items_center()
            .justify_between()
            .gap(spacing.sp_2)
            // SelectTrigger's height classes (select.tsx:38): default
            // `h-9` … `compact:h-8`.
            .h(match self.size {
                SelectSize::Default => {
                    if theme.compact {
                        spacing.h_8
                    } else {
                        spacing.h_9
                    }
                }
            })
            .w_full()
            .min_w(spacing.select_trigger_min_w)
            .rounded(radii.md)
            .border(spacing.h_px)
            .border_color(colors.input)
            .px(spacing.sp_3)
            .py(spacing.sp_2)
            .text_size(theme.typography.sm)
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )])
            .child(StyledText::new(selected_label));

        // `bg-transparent` light (the card fill via [`field_background`]) /
        // `dark:bg-input/30 dark:hover:bg-input/50`.
        trigger = trigger.bg(field_background(theme));
        if theme.is_dark {
            trigger = trigger
                .hover(|style| style.bg(colors.input.opacity(effects.input_dark_hover_alpha)));
        }

        if self.disabled {
            trigger = trigger
                .opacity(effects.disabled_opacity)
                .cursor_not_allowed();
        } else {
            let on_open_change = self.on_open_change.clone();
            let on_open_change_key = self.on_open_change.clone();
            let open = self.open;
            let first_option = self.item_handles.first().cloned();
            trigger = trigger
                .cursor_pointer()
                .focus_visible(|style| {
                    style.border_color(colors.ring).shadow(vec![focus_ring(
                        colors.derived_focus_ring,
                        spacing.ring_width,
                    )])
                })
                .on_click(move |_, window, cx| {
                    if let Some(on_open_change) = &on_open_change {
                        on_open_change(!open, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    // Radix opens the select on Enter/Space/ArrowDown;
                    // ArrowDown while open moves focus onto the first
                    // option. Escape closes — the trigger keeps focus
                    // while the menu is open, so it handles its own
                    // Escape. The select has no last-item jump.
                    let action = trigger_key_action(
                        event.keystroke.key.as_str(),
                        open,
                        &["enter", "space", "down"],
                    );
                    match action {
                        TriggerKeyAction::Close => {
                            if let Some(on_open_change) = &on_open_change_key {
                                on_open_change(false, window, cx);
                            }
                        }
                        TriggerKeyAction::Open => {
                            if let Some(on_open_change) = &on_open_change_key {
                                on_open_change(true, window, cx);
                            }
                        }
                        TriggerKeyAction::First => {
                            if let Some(first_option) = &first_option {
                                first_option.focus(window, cx);
                            }
                        }
                        TriggerKeyAction::Last | TriggerKeyAction::None => {}
                    }
                });
            if let Some(handle) = &self.trigger_handle {
                trigger = trigger.track_focus(handle);
            }
        }

        let mut wrapper = div()
            .id(ElementId::Name(self.name.clone()))
            .relative()
            .child(trigger);

        if self.open && !self.disabled {
            // Selecting runs `on_change(index)`, then closes.
            let items_rc = Rc::new(
                self.options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let on_change = self.on_change.clone();
                        MenuItem::new(option.clone()).on_select(move |window, cx| {
                            if let Some(on_change) = &on_change {
                                on_change(index, window, cx);
                            }
                        })
                    })
                    .collect::<Vec<_>>(),
            );
            let items_menu = Rc::clone(&items_rc);
            let (on_pick, on_escape) = menu_callbacks(
                Rc::clone(&items_rc),
                &self.on_open_change,
                self.trigger_handle.clone(),
            );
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

    /// The grouped select's wrapper — the inline-local anchor mode: the
    /// trigger inside its `relative` wrapper with the menu below it while
    /// open (the create wizard's hand-rolled wrapper, now the widget's
    /// own). The menu stays closed while the select is disabled (the old
    /// row disables the Unity-version select while the template has a
    /// single version).
    fn build_grouped(&self, groups: &[SelectGroup], theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let mut wrapper = div()
            .id(ElementId::Name(self.name.clone()))
            .relative()
            .child(self.grouped_trigger(theme));
        if self.open && !self.disabled {
            wrapper = wrapper.child(anchored_menu_below(
                self.grouped_menu(groups, theme),
                spacing.menu_side_offset,
            ));
        }
        wrapper
    }

    /// The grouped select's trigger — the old `SelectTrigger`: the box
    /// (h-9, w-full, min-w-12.5rem, rounded-md, border-input,
    /// bg-transparent with the dark variants, px-3 py-2, text-sm,
    /// whitespace-nowrap, shadow-xs, the focus-visible ring) with the
    /// value — the [`Select::value_parts`] (line-clamp-1; each part's
    /// optional color; muted-foreground in placeholder mode) and the
    /// ChevronDown icon (size-4, opacity-50, `muted-foreground` per
    /// the trigger's svg descendant rule, select.tsx:38).
    ///
    /// Keys (radix's select trigger): click / Enter / Space / ArrowDown
    /// open a closed menu (ArrowDown while open moves focus onto the
    /// first item); Escape closes while open — the trigger keeps focus,
    /// so it handles its own Escape.
    fn grouped_trigger(&self, theme: &Theme) -> Stateful<Div> {
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let effects = &theme.effects;

        let mut trigger = div()
            .id(ElementId::named_usize(self.name.clone(), TRIGGER_ID_INDEX))
            .role(Role::ComboBox)
            .flex()
            .items_center()
            .justify_between()
            .gap(spacing.sp_2)
            // The old SelectTrigger's `h-9` … `compact:h-8`
            // (select.tsx:38) — the same compact shrink as the flat
            // trigger.
            .h(if theme.compact {
                spacing.h_8
            } else {
                spacing.h_9
            })
            .w_full()
            .min_w(spacing.select_trigger_min_w)
            .rounded(theme.radii.md)
            .border(spacing.h_px)
            .border_color(colors.input)
            .px(spacing.sp_3)
            .py(spacing.sp_2)
            .text_size(theme.typography.sm)
            .whitespace_nowrap()
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )]);

        // `bg-transparent` light (the card fill via [`field_background`]) /
        // `dark:bg-input/30 dark:hover:bg-input/50`.
        trigger = trigger.bg(field_background(theme));
        if theme.is_dark {
            trigger = trigger
                .hover(|style| style.bg(colors.input.opacity(effects.input_dark_hover_alpha)));
        }

        if self.placeholder {
            // `data-[placeholder]:text-muted-foreground`.
            trigger = trigger.text_color(colors.muted_foreground);
        }

        // The value (`*:[span]:last:flex *:last:items-center` + line-clamp-1):
        // the old radix Select portals the selected item's label into the
        // value node, so the host passes the selected item's parts.
        let value_row = value_parts_row(&self.value_parts, spacing)
            .flex_1()
            .truncate();
        trigger = trigger.child(value_row);

        // The ChevronDown icon (`size-4 opacity-50`, select.tsx:45) — the
        // trigger's `[&_svg:not([class*='text-'])]:text-muted-foreground`
        // descendant rule (select.tsx:38) paints it `muted-foreground` in
        // every mode (the icon carries no `text-` class); gpui paints an
        // svg only when its own style carries a text color, so the token
        // is set explicitly on the svg.
        if self.chevron {
            let chevron_color = colors.muted_foreground;
            trigger = trigger.child(
                div()
                    .flex_shrink_0()
                    .opacity(effects.disabled_opacity)
                    .child(
                        svg()
                            .data(&svg_bytes(Icon::ChevronDown, chevron_color))
                            .text_color(chevron_color)
                            .w(spacing.size_4)
                            .h(spacing.size_4),
                    ),
            );
        }

        if self.disabled {
            trigger = trigger
                .opacity(effects.disabled_opacity)
                .cursor_not_allowed();
        } else {
            let on_open_change_click = self.on_open_change.clone();
            let open = self.open;
            let on_open_change_key = self.on_open_change.clone();
            let first_item = self.item_handles.first().cloned();
            trigger = trigger
                .cursor_pointer()
                .focus_visible(|style| {
                    style.border_color(colors.ring).shadow(vec![focus_ring(
                        colors.derived_focus_ring,
                        spacing.ring_width,
                    )])
                })
                .on_click(move |_, window, cx| {
                    if let Some(on_open_change_click) = &on_open_change_click {
                        on_open_change_click(!open, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let action = trigger_key_action(
                        event.keystroke.key.as_str(),
                        open,
                        &["enter", "space", "down"],
                    );
                    match action {
                        TriggerKeyAction::Close => {
                            if let Some(on_open_change_key) = &on_open_change_key {
                                on_open_change_key(false, window, cx);
                            }
                        }
                        TriggerKeyAction::Open => {
                            if let Some(on_open_change_key) = &on_open_change_key {
                                on_open_change_key(true, window, cx);
                            }
                        }
                        TriggerKeyAction::First => {
                            if let Some(first) = &first_item {
                                first.focus(window, cx);
                            }
                        }
                        TriggerKeyAction::Last | TriggerKeyAction::None => {}
                    }
                });
            if let Some(trigger_handle) = &self.trigger_handle {
                trigger = trigger.track_focus(trigger_handle);
            }
        }

        trigger
    }

    /// The grouped select's menu — the old `SelectContent` + `Viewport`
    /// (min-w-8rem, rounded-md, border, bg-popover, p-1, text-sm,
    /// shadow-md) with the groups' `SelectLabel` rows (px-2 py-1.5 text-xs
    /// muted), the `SelectSeparator`s between groups (-mx-1 my-1 h-px
    /// bg-border), and the items (`rounded-sm py-1.5 pl-2 pr-8 text-sm`,
    /// the focus highlight, the arrow-key navigation, and the right-side
    /// Check indicator for the selected item).
    ///
    /// Picking an item runs the host's `on_change` with the item's flat
    /// index (the numbering across all groups), closes the menu, and
    /// restores focus to the trigger — radix's `onCloseAutoFocus`;
    /// Escape closes the same way.
    fn grouped_menu(&self, groups: &[SelectGroup], theme: &Theme) -> Stateful<Div> {
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let effects = &theme.effects;

        let mut menu = div()
            .id(ElementId::named_usize(self.name.clone(), MENU_ID_INDEX))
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

        // The pick/escape ceremony — the frozen `menu_callbacks` (pick →
        // the item's action → close → restore focus; Escape → close +
        // restore) with one shadow `MenuItem` per flat index carrying the
        // host's single `on_change`: the flat select's wiring, applied to
        // the grouped items (the menu below renders from the groups; the
        // shadow items only feed the callbacks).
        let callback_items: Rc<Vec<MenuItem>> = Rc::new(
            groups
                .iter()
                .flat_map(|group| group.items.iter())
                .enumerate()
                .map(|(index, _item)| {
                    let on_change = self.on_change.clone();
                    MenuItem::new("").on_select(move |window, cx| {
                        if let Some(on_change) = &on_change {
                            on_change(index, window, cx);
                        }
                    })
                })
                .collect(),
        );
        let (on_pick, on_escape) = menu_callbacks(
            Rc::clone(&callback_items),
            &self.on_open_change,
            self.trigger_handle.clone(),
        );

        // Escape closes; keydown bubbles from the focused item up to the
        // menu. The same action serves the radix `DismissableLayer`: a
        // pointer-down outside the panel closes the menu like Escape
        // does, and the panel occludes the content behind it.
        if let Some(on_escape) = on_escape {
            let on_dismiss = on_escape.clone();
            menu = menu.on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    on_escape(window, cx);
                }
            });
            menu = menu
                .occlude()
                .on_mouse_down_out(move |_, window, cx| on_dismiss(window, cx));
        }

        // The keyboard-navigation mask (the shared panel's rule): an item
        // is skipped when it is disabled OR the handle pool does not
        // cover its flat index — a short pool degrades to click-only
        // rows.
        let nav_disabled: Vec<bool> = groups
            .iter()
            .flat_map(|group| group.items.iter())
            .enumerate()
            .map(|(index, item)| item.disabled || self.item_handles.get(index).is_none())
            .collect();
        let len = nav_disabled.len();

        let mut flat_index = 0usize;
        for (group_index, group) in groups.iter().enumerate() {
            if group_index > 0 {
                // `SelectSeparator`: `-mx-1 my-1 h-px bg-border` — the negative
                // horizontal margin reaches into the panel's p-1 padding.
                menu = menu.child(
                    div()
                        .mx(px(-spacing.sp_1.as_f32()))
                        .my(spacing.sp_1)
                        .h(spacing.h_px)
                        .bg(colors.border),
                );
            }
            if let Some(label) = &group.label {
                // `SelectLabel`: `px-2 py-1.5 text-xs text-muted-foreground`.
                menu = menu.child(
                    div()
                        .px(spacing.sp_2)
                        .py(spacing.sp_1_5)
                        .text_size(theme.typography.xs)
                        .text_color(colors.muted_foreground)
                        .child(StyledText::new(label.clone())),
                );
            }
            for item in &group.items {
                let index = flat_index;
                flat_index += 1;

                let mut row = div()
                    .id(ElementId::named_usize(
                        self.name.clone(),
                        MENU_ITEM_ID_BASE + index,
                    ))
                    .role(Role::MenuItem)
                    .relative()
                    .flex()
                    .items_center()
                    .gap(spacing.sp_2)
                    .rounded(theme.radii.sm)
                    .py(spacing.sp_1_5)
                    .pl(spacing.sp_2)
                    .pr(spacing.sp_8)
                    .text_size(theme.typography.sm)
                    .cursor_default();

                // `focus:bg-accent focus:text-accent-foreground`; the kit menu
                // highlights mouse hover too (hover moves focus in radix).
                row = row
                    .hover(|style| style.bg(colors.accent).text_color(colors.accent_foreground))
                    .focus(|style| style.bg(colors.accent).text_color(colors.accent_foreground));

                if item.disabled {
                    row = row.opacity(effects.disabled_opacity).cursor_not_allowed();
                } else {
                    let on_pick_item = on_pick.clone();
                    row = row.on_click(move |_, window, cx| {
                        on_pick_item(index, window, cx);
                    });
                    // The click runs even when the handle pool does not
                    // cover the row; only the focus tracking needs the
                    // pool entry.
                    if let Some(handle) = self.item_handles.get(index) {
                        row = row.track_focus(handle);
                    }

                    // Arrow-key navigation across enabled items (radix
                    // wraps) — the kit menu panel's keys.
                    let handles: Vec<FocusHandle> = self.item_handles.to_vec();
                    let nav_disabled = nav_disabled.clone();
                    row = row.on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "home" || key == "end" {
                            let target = if key == "home" {
                                enabled_index(&nav_disabled, 0, len, 1)
                            } else {
                                enabled_index(&nav_disabled, len.saturating_sub(1), len, -1)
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

                // The label parts (`ItemText`'s children).
                row = row.child(value_parts_row(&item.parts, spacing));

                // The indicator: `absolute right-2 flex size-3.5 items-center
                // justify-center` holding the Check icon (size-4,
                // muted-foreground per the item's svg rule) when selected.
                let mut indicator = div()
                    .absolute()
                    .right(spacing.sp_2)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(spacing.size_3_5);
                if item.selected {
                    indicator = indicator.child(
                        svg()
                            .data(&svg_bytes(Icon::Check, colors.muted_foreground))
                            .text_color(colors.muted_foreground)
                            .w(spacing.size_4)
                            .h(spacing.size_4),
                    );
                }
                row = row.child(indicator);

                menu = menu.child(row);
            }
        }

        menu
    }
}

/// The select value parts row — the multi-run, per-run-colored label the
/// grouped select renders in its trigger and menu items (the old radix
/// Select portals the selected item's label into the trigger's value
/// node, so the trigger and the menu item render the same parts). The
/// inter-part gap is the old `gap-2` — the trigger's
/// `*:data-[slot=select-value]:gap-2` (select.tsx:38) and the item's
/// `*:[span]:last:gap-2` (select.tsx:144). The old `{" "}` space between
/// the parts (-create-project.tsx:365) is trailing whitespace in the
/// value's anonymous flex item: Chromium strips it (measured zero-width,
/// the badge lands at the same offset with or without it), so the gap
/// alone reproduces the old spacing.
fn value_parts_row(parts: &[(SharedString, Option<Rgba>)], spacing: &Spacing) -> Div {
    let mut row = div().flex().items_center().gap(spacing.sp_2);
    for (text, color) in parts {
        let mut part = div().child(StyledText::new(text.clone()));
        if let Some(color) = color {
            part = part.text_color(*color);
        }
        row = row.child(part);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{
        assert_pixel_near, capture_widget, count_pixels_near, over, parse_hex, pixel_rgb, point,
        redraw_window, simulate_key_press, to_hex,
    };
    use gpui::{IntoElement, Render, Rgba, Size, TestAppContext, VisualTestContext, px};
    use std::cell::RefCell;

    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(300.0),
            height: px(200.0),
        }
    }

    /// Host view for checkbox render/interaction tests.
    struct CheckboxHost {
        theme: &'static Theme,
        checked: bool,
        disabled: bool,
        handle: FocusHandle,
        toggles: Rc<RefCell<Vec<bool>>>,
    }

    impl CheckboxHost {
        fn new(theme: &'static Theme, checked: bool, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                checked,
                disabled: false,
                handle: cx.focus_handle(),
                toggles: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Render for CheckboxHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let toggles = Rc::clone(&self.toggles);
            let handle = self.handle.clone();
            let disabled = self.disabled;
            let entity = cx.entity();
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                Checkbox::new("host-checkbox", self.checked)
                    .disabled(disabled)
                    .focus_handle(&handle)
                    .on_change(move |checked, _, cx| {
                        toggles.borrow_mut().push(checked);
                        cx.update_entity(&entity, move |host, _| host.checked = checked);
                    })
                    .build(self.theme),
            )
        }
    }

    /// Unchecked light: transparent box over the page, `--primary` border.
    #[cfg(target_os = "linux")]
    #[test]
    fn unchecked_checkbox_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| app.new(|cx| CheckboxHost::new(theme, false, cx)),
                window_size(),
            );
            // Interior: the box's shadow-xs (black @ derived_shadow_xs)
            // paints behind the full bounds; light's opaque card fill hides
            // it, dark = input@0.3 over the shaded page showing through.
            let shaded_page = over(parse_hex_rgba("#2094f3"), theme.colors.derived_shadow_xs);
            let interior = if dark {
                over(
                    shaded_page,
                    Rgba {
                        r: theme.colors.input.r,
                        g: theme.colors.input.g,
                        b: theme.colors.input.b,
                        a: 0.3,
                    },
                )
            } else {
                theme.colors.card
            };
            assert_pixel_near(&img, 8, 8, parse_hex(&to_hex(interior)), 3, "interior");
            // Border pixel (0,8): `--primary`.
            assert_pixel_near(
                &img,
                0,
                8,
                parse_hex(&to_hex(theme.colors.primary)),
                3,
                "primary border",
            );
        }
    }

    fn parse_hex_rgba(value: &str) -> Rgba {
        let color = parse_hex(value);
        Rgba {
            r: color[0] as f32 / 255.0,
            g: color[1] as f32 / 255.0,
            b: color[2] as f32 / 255.0,
            a: 1.0,
        }
    }

    /// Checked light: `--primary` fill with the `✓` glyph (count-based so
    /// the glyph strokes don't matter).
    #[cfg(target_os = "linux")]
    #[test]
    fn checked_checkbox_paints_primary_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| app.new(|cx| CheckboxHost::new(theme, true, cx)),
                window_size(),
            );
            assert!(
                count_pixels_near(&img, parse_hex(&to_hex(theme.colors.primary)), 3) >= 100,
                "checked checkbox must paint --primary in dark={dark}"
            );
        }
    }

    #[gpui::test]
    async fn checkbox_click_and_keyboard_toggle(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| CheckboxHost::new(Theme::light(), false, cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Click toggles (the 16px box sits at the origin).
        cx.simulate_click(point(8.0, 8.0), gpui::Modifiers::default());
        cx.run_until_parked();

        // Keyboard: focus + Space toggles again. gpui synthesizes the
        // click on KeyUp, and the KeyUp click listener only exists on a
        // painted frame where the element is focused — repaint after
        // focusing and dispatch a full press (down + up).
        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "space", &mut cx);

        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .toggles
                .borrow()
                .clone())
                .unwrap(),
            vec![true, false],
            "click then Space must toggle twice"
        );
    }

    /// Host view for separator/card renders.
    struct FormHost {
        theme: &'static Theme,
    }

    impl Render for FormHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                div()
                    .flex()
                    .flex_col()
                    .child(Separator::new().build(self.theme))
                    .child(
                        div()
                            .p(px(8.0))
                            .child(Card::new().child(div().size(px(40.0))).build(self.theme)),
                    ),
            )
        }
    }

    /// Separator paints `--border`; card paints `--card` inside its
    /// `--border` edge.
    #[cfg(target_os = "linux")]
    #[test]
    fn separator_and_card_paint_tokens() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(move |_, app| app.new(|_| FormHost { theme }), window_size());
            // Separator: 1px `--border` row at y=0.
            assert_pixel_near(
                &img,
                150,
                0,
                parse_hex(&to_hex(theme.colors.border)),
                3,
                &format!("separator in dark={dark}"),
            );
            // Card starts at y=1 (separator) + 8 (padding): border row
            // y=9, card interior below.
            assert_pixel_near(
                &img,
                150,
                9,
                parse_hex(&to_hex(theme.colors.border)),
                3,
                &format!("card top border in dark={dark}"),
            );
            assert_pixel_near(
                &img,
                150,
                20,
                parse_hex(&to_hex(theme.colors.card)),
                3,
                &format!("card background in dark={dark}"),
            );
        }
    }

    /// Host view for select tests.
    struct SelectHost {
        theme: &'static Theme,
        size: SelectSize,
        open: bool,
        trigger_handle: FocusHandle,
        item_handles: Vec<FocusHandle>,
        changes: Rc<RefCell<Vec<usize>>>,
    }

    impl SelectHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                size: SelectSize::default(),
                open: false,
                trigger_handle: cx.focus_handle(),
                item_handles: (0..3).map(|_| cx.focus_handle()).collect(),
                changes: Rc::new(RefCell::new(Vec::new())),
            }
        }

        fn with_size(mut self, size: SelectSize) -> Self {
            self.size = size;
            self
        }
    }

    impl Render for SelectHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let changes = Rc::clone(&self.changes);
            let entity = cx.entity();
            let trigger_handle = self.trigger_handle.clone();
            let item_handles = self.item_handles.clone();
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                Select::new(
                    "host-select",
                    vec!["Light", "Dark", "System"],
                    1,
                    &item_handles,
                )
                .trigger_handle(&trigger_handle)
                .open(self.open)
                .size(self.size)
                .on_change(move |index, _, _| changes.borrow_mut().push(index))
                .on_open_change(move |open, _, cx| {
                    cx.update_entity(&entity, |host, cx| {
                        host.open = open;
                        cx.notify();
                    });
                })
                .build(self.theme),
            )
        }
    }

    /// The old SelectTrigger's size classes (select.tsx:38): default
    /// `h-9` / `compact:h-8`. The trigger's bottom border row
    /// sits at y = h-1 (x clear of the `rounded-md` corner arcs); the
    /// pixel below the trigger is the shaded page, not the border.
    #[cfg(target_os = "linux")]
    #[test]
    fn select_size_default_shrinks_under_compact() {
        let size = SelectSize::Default;
        for (theme, expected_h) in [(Theme::light(), 36.0), (Theme::light_compact(), 32.0)] {
            let img = capture_widget(
                move |_, app| app.new(|cx| SelectHost::new(theme, cx).with_size(size)),
                window_size(),
            );
            let input = parse_hex(&to_hex(theme.colors.input));
            assert_pixel_near(
                &img,
                15,
                (expected_h - 1.0) as u32,
                input,
                3,
                &format!(
                    "{size:?} trigger at {expected_h}px (compact={})",
                    theme.compact
                ),
            );
            let below = pixel_rgb(&img, 15, expected_h as u32 + 3);
            let drift = (0..3)
                .map(|channel| below[channel].abs_diff(input[channel]))
                .max()
                .unwrap_or(0);
            assert!(
                drift > 20,
                "{size:?} trigger must end at {expected_h}px under compact={}: the pixel below reads as the border (drift {drift})",
                theme.compact,
            );
        }
    }

    /// Trigger: `--input` border, transparent (light) / `input@0.3` (dark)
    /// fill.
    #[cfg(target_os = "linux")]
    #[test]
    fn select_trigger_paints_input_tokens_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| app.new(|cx| SelectHost::new(theme, cx)),
                window_size(),
            );
            // h-9 trigger at the origin: border row y=18 middle, x=0.
            assert_pixel_near(
                &img,
                0,
                18,
                parse_hex(&to_hex(theme.colors.input)),
                3,
                &format!("input border in dark={dark}"),
            );
            // Interior: the trigger's shadow-xs (black @ derived_shadow_xs)
            // paints behind the full bounds; light's opaque card fill hides
            // it, dark = input@0.3 over the shaded page showing through.
            let shaded_page = over(parse_hex_rgba("#2094f3"), theme.colors.derived_shadow_xs);
            let interior = if dark {
                over(
                    shaded_page,
                    Rgba {
                        r: theme.colors.input.r,
                        g: theme.colors.input.g,
                        b: theme.colors.input.b,
                        a: 0.3,
                    },
                )
            } else {
                theme.colors.card
            };
            assert_pixel_near(
                &img,
                100,
                18,
                parse_hex(&to_hex(interior)),
                3,
                &format!("trigger fill in dark={dark}"),
            );
        }
    }

    #[gpui::test]
    async fn select_opens_and_selecting_closes(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| SelectHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Click the trigger (h-9 at the origin) → open.
        cx.simulate_click(point(20.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "trigger click must open the select"
        );

        // Menu below the trigger (y 40+): the first row ("Light") sits at
        // y 45..~71 (1px border + 4px padding + py-1.5 + text-sm).
        cx.simulate_click(point(30.0, 55.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "selecting must close the select"
        );
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .changes
                .borrow()
                .clone())
                .unwrap(),
            vec![0],
            "the first option must fire on_change(0)"
        );
    }

    #[gpui::test]
    async fn select_keyboard_opens_and_arrow_navigates(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| SelectHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Focus the trigger, Enter opens.
        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).trigger_handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "Enter on the trigger must open the select"
        );

        // ArrowDown while open moves focus onto the first option.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let first = cx
            .read_window(&window, |entity, cx| {
                entity.read(cx).item_handles[0].clone()
            })
            .unwrap();
        assert!(
            cx.update(|window, _| first.is_focused(window)),
            "ArrowDown on the open trigger must focus the first option"
        );

        // ArrowDown from the first option moves to the second.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let second = cx
            .read_window(&window, |entity, cx| {
                entity.read(cx).item_handles[1].clone()
            })
            .unwrap();
        assert!(
            cx.update(|window, _| second.is_focused(window)),
            "ArrowDown from the first option must focus the second"
        );

        // Enter activates the focused option: on_change(1), close, and
        // focus returns to the trigger.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "selecting must close the select"
        );
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .changes
                .borrow()
                .clone())
                .unwrap(),
            vec![1],
            "the focused option must fire on_change(1)"
        );
        assert!(
            cx.update(|window, _| handle.is_focused(window)),
            "selecting must return focus to the trigger"
        );

        // Escape closes too (reopen with Enter first).
        redraw_window(*window, &mut cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "Enter must reopen the select"
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "escape must close the select"
        );
    }

    /// Host view for grouped-select tests — the create wizard's rich
    /// fork shape: two groups (the first labelled, the second ungrouped),
    /// a disabled middle item, a two-run value with the green badge, and
    /// the placeholder/chevron knobs.
    struct GroupedSelectHost {
        theme: &'static Theme,
        open: bool,
        placeholder: bool,
        chevron: bool,
        trigger_handle: FocusHandle,
        item_handles: Vec<FocusHandle>,
        changes: Rc<RefCell<Vec<usize>>>,
    }

    impl GroupedSelectHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                open: false,
                placeholder: false,
                chevron: false,
                trigger_handle: cx.focus_handle(),
                item_handles: (0..3).map(|_| cx.focus_handle()).collect(),
                changes: Rc::new(RefCell::new(Vec::new())),
            }
        }

        fn with_placeholder(mut self, placeholder: bool) -> Self {
            self.placeholder = placeholder;
            self
        }

        fn with_chevron(mut self, chevron: bool) -> Self {
            self.chevron = chevron;
            self
        }
    }

    impl Render for GroupedSelectHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let changes = Rc::clone(&self.changes);
            let entity = cx.entity();
            let trigger_handle = self.trigger_handle.clone();
            let item_handles = self.item_handles.clone();
            let success = self.theme.colors.success;
            // The uncolored value run inherits the host text color (the
            // app's view root paints `--foreground`; the capture's default
            // would be gpui's black).
            div()
                .size_full()
                .bg(gpui::rgb(0x2094f3))
                .text_color(self.theme.colors.foreground)
                .child(
                    Select::new_grouped(
                        "host-grouped-select",
                        vec![
                            SelectGroup::new(
                                Some(SharedString::from("Group One")),
                                vec![
                                    SelectItem::new(vec![(SharedString::from("2.0"), None)]),
                                    SelectItem::new(vec![(SharedString::from("1.9"), None)])
                                        .disabled(true),
                                ],
                            ),
                            SelectGroup::new(
                                None,
                                vec![
                                    SelectItem::new(vec![(SharedString::from("3.0"), None)])
                                        .selected(true),
                                ],
                            ),
                        ],
                        &item_handles,
                    )
                    .trigger_handle(&trigger_handle)
                    .value_parts(vec![
                        (SharedString::from("2.0"), None),
                        (SharedString::from("Latest"), Some(success)),
                    ])
                    .placeholder(self.placeholder)
                    .chevron(self.chevron)
                    .open(self.open)
                    .on_change(move |index, _, _| changes.borrow_mut().push(index))
                    .on_open_change(move |open, _, cx| {
                        cx.update_entity(&entity, |host, cx| {
                            host.open = open;
                            cx.notify();
                        });
                    })
                    .build(self.theme),
                )
        }
    }

    /// The grouped menu navigates on the flat index across groups and
    /// skips disabled items; picking reports the flat index.
    #[gpui::test]
    async fn grouped_select_navigation_skips_disabled_and_reports_flat_indices(
        cx: &mut TestAppContext,
    ) {
        let window = cx.add_window(|_, cx| GroupedSelectHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Click the trigger (h-9 at the origin) → open.
        cx.simulate_click(point(20.0, 18.0), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "trigger click must open the grouped select"
        );

        // Focus the trigger, ArrowDown → the first enabled item (flat
        // index 0).
        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).trigger_handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let first = cx
            .read_window(&window, |entity, cx| {
                entity.read(cx).item_handles[0].clone()
            })
            .unwrap();
        assert!(
            cx.update(|window, _| first.is_focused(window)),
            "ArrowDown on the open trigger must focus the first item"
        );

        // ArrowDown skips the disabled middle item (flat index 1) onto
        // the ungrouped run's item — the numbering runs across groups.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "down", &mut cx);
        cx.run_until_parked();
        let third = cx
            .read_window(&window, |entity, cx| {
                entity.read(cx).item_handles[2].clone()
            })
            .unwrap();
        assert!(
            cx.update(|window, _| third.is_focused(window)),
            "ArrowDown from the first item must skip the disabled one"
        );

        // Enter activates the focused item: on_change(2) — the flat index
        // — close, and focus returns to the trigger.
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        cx.run_until_parked();
        assert!(
            !cx.read_window(&window, |entity, cx| entity.read(cx).open)
                .unwrap(),
            "selecting must close the grouped select"
        );
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity
                .read(cx)
                .changes
                .borrow()
                .clone())
                .unwrap(),
            vec![2],
            "the focused item must report its flat index across groups"
        );
        assert!(
            cx.update(|window, _| handle.is_focused(window)),
            "selecting must return focus to the trigger"
        );
    }

    /// The grouped trigger paints the value parts: the uncolored run in
    /// the inherited foreground, the badge run in its per-run color
    /// (chevron off isolates the value).
    #[cfg(target_os = "linux")]
    #[test]
    fn grouped_trigger_paints_value_parts() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| app.new(|cx| GroupedSelectHost::new(theme, cx).with_chevron(false)),
                window_size(),
            );
            assert!(
                count_pixels_near(&img, parse_hex(&to_hex(theme.colors.success)), 2) > 0,
                "the badge run must paint its per-run color in dark={dark}"
            );
            assert!(
                count_pixels_near(&img, parse_hex(&to_hex(theme.colors.foreground)), 2) > 0,
                "the uncolored run must paint the foreground in dark={dark}"
            );
        }
    }

    /// Placeholder mode paints the trigger value `muted-foreground`
    /// (the uncolored run); off, it paints the foreground (chevron off
    /// and the badge's unique success color isolate the runs).
    #[cfg(target_os = "linux")]
    #[test]
    fn grouped_placeholder_mode_paints_muted() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|cx| {
                        GroupedSelectHost::new(theme, cx)
                            .with_placeholder(true)
                            .with_chevron(false)
                    })
                },
                window_size(),
            );
            assert!(
                count_pixels_near(&img, parse_hex(&to_hex(theme.colors.muted_foreground)), 2) > 0,
                "placeholder mode must paint the value muted in dark={dark}"
            );

            let img = capture_widget(
                move |_, app| app.new(|cx| GroupedSelectHost::new(theme, cx).with_chevron(false)),
                window_size(),
            );
            assert!(
                count_pixels_near(&img, parse_hex(&to_hex(theme.colors.foreground)), 2) > 0,
                "without placeholder the value must paint the foreground in dark={dark}"
            );
        }
    }

    /// The chevron knob: the ChevronDown icon paints at the trigger's
    /// right edge (the arm-1 centerline pixel sits exactly on the
    /// stroke); off, that pixel is the trigger fill. The stroke paints
    /// `muted-foreground` in every mode — the trigger's svg descendant
    /// rule (select.tsx:38) colors it regardless of placeholder mode.
    #[cfg(target_os = "linux")]
    #[test]
    fn grouped_chevron_knob() {
        let theme = Theme::light();
        let fill = parse_hex(&to_hex(theme.colors.card));

        let img = capture_widget(
            move |_, app| app.new(|cx| GroupedSelectHost::new(theme, cx).with_chevron(true)),
            window_size(),
        );
        let painted = pixel_rgb(&img, 278, 18);
        let drift = (0..3)
            .map(|channel| painted[channel].abs_diff(fill[channel]))
            .max()
            .unwrap_or(0);
        assert!(
            drift > 20,
            "the chevron stroke must paint at the trigger's right edge (drift {drift})"
        );

        // The stroke's color: `muted-foreground`, never the trigger's
        // foreground (the svg descendant rule paints it in all modes).
        // Two measured subtleties in the comparison:
        // - the stroke composites over the trigger fill at
        //   `disabled_opacity` (0.5), so the targets are both tokens
        //   blended over `fill`; raw tokens cannot discriminate — a
        //   foreground stroke blended 50% toward white ((150,150,155)
        //   from (46,46,56) on (255,255,255)) sits closer to raw muted
        //   (#737373) than to raw foreground;
        // - the sample is the darkest (most-covered) pixel of the
        //   chevron box, where the stroke core reaches full coverage;
        //   shallow AA pixels (e.g. (278,18), coverage ~0.24) sit
        //   between the blended targets under either color.
        let blended_over_fill = |token: [u8; 3]| -> [u8; 3] {
            let mut out = [0u8; 3];
            for channel in 0..3 {
                out[channel] = ((u16::from(token[channel]) + u16::from(fill[channel])) / 2) as u8;
            }
            out
        };
        let muted = blended_over_fill(parse_hex(&to_hex(theme.colors.muted_foreground)));
        let foreground = blended_over_fill(parse_hex(&to_hex(theme.colors.foreground)));
        let weight = |p: [u8; 3]| p.iter().map(|&c| u16::from(c)).sum::<u16>();
        let mut darkest = [u8::MAX; 3];
        for y in 6..31u32 {
            for x in 266..294u32 {
                let pixel = pixel_rgb(&img, x, y);
                if weight(pixel) < weight(darkest) {
                    darkest = pixel;
                }
            }
        }
        let muted_drift = (0..3)
            .map(|channel| darkest[channel].abs_diff(muted[channel]))
            .max()
            .unwrap_or(0);
        let foreground_drift = (0..3)
            .map(|channel| darkest[channel].abs_diff(foreground[channel]))
            .max()
            .unwrap_or(0);
        assert!(
            muted_drift < foreground_drift,
            "the chevron stroke must paint muted-foreground, not the \
             trigger foreground (darkest stroke pixel {darkest:?}, muted \
             drift {muted_drift} vs {foreground_drift})"
        );

        let img = capture_widget(
            move |_, app| app.new(|cx| GroupedSelectHost::new(theme, cx).with_chevron(false)),
            window_size(),
        );
        let painted = pixel_rgb(&img, 278, 18);
        let drift = (0..3)
            .map(|channel| painted[channel].abs_diff(fill[channel]))
            .max()
            .unwrap_or(0);
        assert!(
            drift < 5,
            "without the chevron the sample pixel must be the trigger fill (drift {drift})"
        );
    }
}
