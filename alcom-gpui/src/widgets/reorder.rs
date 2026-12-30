/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The reorder widgets — the drag-reorderable list (mirrors the old UI's
//! repositories page: dnd-kit with the pointer sensor ONLY, no keyboard
//! reorder there, so none here either — that parity gap is intentional)
//! and the button-row reorder affordance (the old `ReorderableList.tsx`'s
//! add/remove/swap buttons, shared by the projects launch-options dialog
//! and the settings editors). Dropping a row on another row reports
//! `(dragged, target)` indices to the host, which applies [`array_move`]
//! (dnd-kit's `arrayMove` semantics) to its own data.
//!
//! Drag visuals: gpui renders the dragged item through the constructor's
//! ghost entity — the kit snapshots the popover/menu token styles into the
//! ghost (a chip with `bg-popover`, `border`, `rounded-sm`, `text-sm`),
//! because the drag constructor must be `'static`.
//!
//! gpui starts a drag after the pointer moves 2px (`DRAG_THRESHOLD`) from
//! the mouse-down position — the same gesture the old UI's PointerSensor
//! uses.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Pixels, Render, Rgba, Role, SharedString,
    Stateful, StyledText, Window, div,
};

use crate::projects::icons::{Icon, svg_bytes};
use crate::theme::Theme;
use crate::widgets::ReorderAction;
use crate::widgets::button::{Button, ButtonIcon, ButtonSize, ButtonVariant};

/// Moves the item at `from` to `to` — dnd-kit's `arrayMove`:
/// `arrayMove([0,1,2,3], 0, 2) == [1,2,0,3]`,
/// `arrayMove([0,1,2,3], 3, 1) == [0,3,1,2]`,
/// `arrayMove([0,1,2,3], 0, 3) == [1,2,3,0]`.
///
/// # Panics
///
/// If `from` is out of range (caller invariant: indices come from
/// rendered rows). `to` may equal the post-removal length (drop on the
/// last position appends), matching `Array.splice` clamping.
pub fn array_move<T>(values: &mut Vec<T>, from: usize, to: usize) {
    let item = values.remove(from);
    values.insert(to, item);
}

/// The ghost chip's style, snapshotted from tokens at build time so the
/// drag constructor (which must be `'static`) owns it.
#[derive(Clone, Copy)]
struct GhostStyle {
    background: gpui::Rgba,
    border: gpui::Rgba,
    text: gpui::Rgba,
    border_width: Pixels,
    radius: Pixels,
    text_size: Pixels,
    padding_x: Pixels,
    padding_y: Pixels,
}

/// The entity gpui paints while a row is being dragged.
struct DragGhost {
    label: SharedString,
    style: GhostStyle,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(self.style.padding_x)
            .py(self.style.padding_y)
            .rounded(self.style.radius)
            .border(self.style.border_width)
            .border_color(self.style.border)
            .bg(self.style.background)
            .text_color(self.style.text)
            .text_size(self.style.text_size)
            .child(StyledText::new(self.label.clone()))
    }
}

/// A list whose rows reorder by pointer drag.
pub struct DragReorderList {
    name: SharedString,
    items: Vec<SharedString>,
    item_height: Pixels,
    /// Per-row content override (see [`DragReorderList::row_renderer`]).
    row_renderer: Option<Box<dyn FnMut(usize) -> AnyElement>>,
    on_reorder: Option<Rc<ReorderAction>>,
}

impl DragReorderList {
    /// `name` namespaces the row element ids.
    pub fn new(
        name: impl Into<SharedString>,
        items: Vec<impl Into<SharedString>>,
        item_height: Pixels,
    ) -> Self {
        Self {
            name: name.into(),
            items: items.into_iter().map(Into::into).collect(),
            item_height,
            row_renderer: None,
            on_reorder: None,
        }
    }

    /// Called with `(dragged, target)` when a row is dropped on another
    /// row; the host applies [`array_move`] to its data.
    pub fn on_reorder(
        mut self,
        on_reorder: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_reorder = Some(Rc::new(on_reorder));
        self
    }

    /// Overrides the rows' inner content — the old UI's `ReorderableList`
    /// `renderItem` / the repositories page's rich rows. gpui elements are
    /// values, so the renderer builds a row's element from its index alone
    /// (no window or app context). The row chrome stays the kit's
    /// token-styled one (height, padding, text style, cursor, drag/drop
    /// wiring); `items` still provides the row count and the drag ghost's
    /// label.
    pub fn row_renderer(mut self, render: impl FnMut(usize) -> AnyElement + 'static) -> Self {
        self.row_renderer = Some(Box::new(render));
        self
    }

    /// Renders the list from theme tokens only.
    pub fn build(mut self, theme: &Theme) -> Stateful<Div> {
        let spacing = &theme.spacing;
        let radii = &theme.radii;
        let colors = &theme.colors;

        let style = GhostStyle {
            background: colors.popover,
            border: colors.border,
            text: colors.popover_foreground,
            border_width: spacing.h_px,
            radius: radii.sm,
            text_size: theme.typography.sm,
            padding_x: spacing.sp_2,
            padding_y: spacing.sp_1_5,
        };

        let mut list = div()
            .id(ElementId::Name(self.name.clone()))
            .flex()
            .flex_col();

        let mut row_renderer = self.row_renderer.take();
        for (index, label) in self.items.into_iter().enumerate() {
            let on_reorder = self.on_reorder.clone();
            let ghost_style = style;
            let ghost_label = label.clone();
            let row = div()
                .id(ElementId::named_usize(self.name.clone(), 10 + index))
                .role(Role::ListItem)
                .h(self.item_height)
                .w_full()
                .flex()
                .items_center()
                .px(spacing.sp_3)
                .text_size(theme.typography.sm)
                .text_color(colors.foreground)
                .cursor_pointer()
                .on_drag(index, move |_, _, _window, app| {
                    app.new(|_| DragGhost {
                        label: ghost_label.clone(),
                        style: ghost_style,
                    })
                })
                .on_drop(move |dragged: &usize, window, cx| {
                    if let Some(on_reorder) = &on_reorder {
                        on_reorder(*dragged, index, window, cx);
                    }
                });
            let row = match row_renderer.as_mut() {
                Some(render) => row.child(render(index)),
                None => row.child(StyledText::new(label)),
            };
            list = list.child(row);
        }

        list
    }
}

/// A ghost icon button for a `ReorderableList` row's controls — the old
/// UI's `CirclePlus` / `CircleMinus` / `ArrowUp` / `ArrowDown` buttons
/// (`ReorderableList.tsx`): ghost variant, the kit's closest square icon
/// size, a disabled state the old `disabled` prop renders inert.
pub(crate) fn reorder_icon_button(
    id: String,
    icon: Icon,
    color: Rgba,
    icon_size: Pixels,
    disabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    Button::icon_only(ElementId::Name(SharedString::from(id)))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconXs)
        .disabled(disabled)
        .icon(ButtonIcon::new(svg_bytes(icon, color), icon_size, color))
        .on_click(on_click)
        .build(theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{
        capture_widget, count_pixels_near, parse_hex, point, to_hex,
    };
    use gpui::{
        IntoElement, Modifiers, MouseButton, Render, Size, TestAppContext, VisualTestContext, px,
    };
    use std::cell::RefCell;

    #[test]
    fn array_move_matches_dnd_kit_semantics() {
        let mut values = vec![0, 1, 2, 3];
        array_move(&mut values, 0, 2);
        assert_eq!(values, vec![1, 2, 0, 3]);

        let mut values = vec![0, 1, 2, 3];
        array_move(&mut values, 3, 1);
        assert_eq!(values, vec![0, 3, 1, 2]);

        let mut values = vec![0, 1, 2, 3];
        array_move(&mut values, 0, 3);
        assert_eq!(values, vec![1, 2, 3, 0]);

        let mut values = vec!["a", "b"];
        array_move(&mut values, 1, 0);
        assert_eq!(values, vec!["b", "a"]);
    }

    /// Host view: four rows of 32px; reorders recorded in a cell; `theme`
    /// selects the palette; `render_rows` switches the rows to the
    /// renderer override.
    struct ReorderHost {
        reorders: Rc<RefCell<Vec<(usize, usize)>>>,
        theme: &'static Theme,
        render_rows: bool,
    }

    impl Render for ReorderHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let reorders = Rc::clone(&self.reorders);
            let mut list = DragReorderList::new(
                "host-reorder",
                vec!["Alpha", "Beta", "Gamma", "Delta"],
                px(32.0),
            )
            .on_reorder(move |from, to, _, _| reorders.borrow_mut().push((from, to)));
            if self.render_rows {
                list = list.row_renderer(|index| {
                    div()
                        .size_full()
                        .bg(gpui::rgb(0x00ff00))
                        .child(StyledText::new(format!("row {index}")))
                        .into_any_element()
                });
            }
            div()
                .size_full()
                .bg(gpui::rgb(0x2094f3))
                .child(list.build(self.theme))
        }
    }

    /// Pointer drag (press on row 0, move past the 2px threshold onto
    /// row 2, release) reports `(0, 2)` — the old UI's PointerSensor
    /// gesture.
    #[gpui::test]
    async fn dragging_row_zero_onto_row_two_reports_the_pair(cx: &mut TestAppContext) {
        let reorders = Rc::new(RefCell::new(Vec::new()));
        let host_reorders = Rc::clone(&reorders);
        let window = cx.add_window(move |_, _| ReorderHost {
            reorders: host_reorders,
            theme: Theme::light(),
            render_rows: false,
        });
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Rows: 0 y0..32, 2 y64..96. Press on row 0, move to row 2
        // (past the 2px threshold), release there.
        let modifiers = Modifiers::default();
        cx.simulate_mouse_down(point(20.0, 10.0), MouseButton::Left, modifiers);
        cx.simulate_mouse_move(point(20.0, 75.0), MouseButton::Left, modifiers);
        cx.run_until_parked();
        cx.simulate_mouse_up(point(20.0, 75.0), MouseButton::Left, modifiers);
        cx.run_until_parked();

        assert_eq!(
            reorders.borrow().clone(),
            vec![(0, 2)],
            "drop on row 2 must report (dragged=0, target=2)"
        );
    }

    /// Render test: the rows paint their labels in the theme's
    /// `--foreground` over the host background, in both themes.
    #[cfg(target_os = "linux")]
    #[test]
    fn rows_paint_labels_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let fg = parse_hex(&to_hex(theme.colors.foreground));
            let img = capture_widget(
                move |_, app| {
                    app.new(|_| ReorderHost {
                        reorders: Rc::new(RefCell::new(Vec::new())),
                        theme,
                        render_rows: false,
                    })
                },
                Size {
                    width: px(200.0),
                    height: px(160.0),
                },
            );
            assert!(
                count_pixels_near(&img, fg, 2) > 0,
                "row labels must paint in --foreground (dark={dark})"
            );
        }
    }

    /// `row_renderer` rows still drag: dropping row 0 on row 2 reports
    /// `(0, 2)` (the old UI's PointerSensor gesture).
    #[gpui::test]
    async fn dragging_renderer_rows_reports_the_pair(cx: &mut TestAppContext) {
        let reorders = Rc::new(RefCell::new(Vec::new()));
        let host_reorders = Rc::clone(&reorders);
        let window = cx.add_window(move |_, _| ReorderHost {
            reorders: host_reorders,
            theme: Theme::light(),
            render_rows: true,
        });
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        let modifiers = Modifiers::default();
        cx.simulate_mouse_down(point(20.0, 10.0), MouseButton::Left, modifiers);
        cx.simulate_mouse_move(point(20.0, 75.0), MouseButton::Left, modifiers);
        cx.run_until_parked();
        cx.simulate_mouse_up(point(20.0, 75.0), MouseButton::Left, modifiers);
        cx.run_until_parked();

        assert_eq!(
            reorders.borrow().clone(),
            vec![(0, 2)],
            "drop on row 2 must report (dragged=0, target=2) with renderer rows"
        );
    }

    /// `row_renderer` rows paint the host's own content, not the labels.
    #[cfg(target_os = "linux")]
    #[test]
    fn custom_renderer_rows_paint_their_content() {
        let img = capture_widget(
            |_, app| {
                app.new(|_| ReorderHost {
                    reorders: Rc::new(RefCell::new(Vec::new())),
                    theme: Theme::light(),
                    render_rows: true,
                })
            },
            Size {
                width: px(200.0),
                height: px(160.0),
            },
        );
        assert!(
            count_pixels_near(&img, [0, 255, 0], 2) > 0,
            "renderer rows must paint the host's own content"
        );
    }
}
