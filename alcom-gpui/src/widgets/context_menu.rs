/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The context-menu widget — mirrors the old UI's radix `ContextMenu`
//! usage: right-clicking a region opens the shared menu panel at the
//! pointer position (the panel itself is
//! [`crate::widgets::dropdown::menu_panel_sized`], so items, keyboard navigation
//! and destructive/disabled semantics are identical to the dropdown's).
//!
//! The host renders its own trigger region and wires the right click:
//! [`ContextMenu::position_from_event`] extracts the pointer position from
//! the `on_aux_click` event (or use [`aux_click_listener`]), the host
//! stores it, and [`ContextMenu::open_at`] paints the menu there
//! (Window-mode anchoring — the menu is not confined to its wrapper).
//! [`ContextMenu::open_below`] anchors the panel below a trigger's
//! bounds instead (the old `DropdownMenu`/`Select` placement), and
//! [`ContextMenu::menu_width`] width-matches the panel to a trigger.
//!
//! Keyboard parity (radix context menu): Escape closes, Up/Down/Home/End
//! move between enabled items, Enter/Space activate. An outside
//! pointer-down dismisses the open menu (radix's `DismissableLayer`, via
//! the shared panel). Collision flipping: `open_below` flips above the
//! trigger when it does not fit below (gpui's `Anchored`); `open_at`
//! positions at the pointer, which radix also does not collision-handle.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FocusHandle, Pixels, Point, SharedString, Stateful,
    Window, div, point, px,
};

use crate::theme::Theme;
use crate::widgets::BoolAction;
use crate::widgets::dropdown::{MenuItem, menu_callbacks, menu_panel_sized};

/// A hand-built context menu: the shared menu panel anchored at a window
/// position, rendered only while [`ContextMenu::open_at`] is `Some`.
pub struct ContextMenu<'a> {
    name: SharedString,
    items: Vec<MenuItem>,
    item_handles: &'a [FocusHandle],
    open_at: Option<Point<Pixels>>,
    /// The open-below trigger bounds + side offset ([`ContextMenu::open_below`]).
    open_below: Option<(Bounds<Pixels>, Pixels)>,
    /// The explicit panel width ([`ContextMenu::menu_width`]).
    menu_width: Option<Pixels>,
    on_open_change: Option<Rc<BoolAction>>,
}

impl<'a> ContextMenu<'a> {
    /// `name` namespaces the element ids of the menu and its items.
    pub fn new(
        name: impl Into<SharedString>,
        items: Vec<MenuItem>,
        item_handles: &'a [FocusHandle],
    ) -> Self {
        Self {
            name: name.into(),
            items,
            item_handles,
            open_at: None,
            open_below: None,
            menu_width: None,
            on_open_change: None,
        }
    }

    /// `Some(position)` paints the menu with its top-left at `position`
    /// (window coordinates); `None` renders nothing.
    pub fn open_at(mut self, position: Option<Point<Pixels>>) -> Self {
        self.open_at = position;
        self
    }

    /// Opens the menu below `trigger` (window coordinates), left-aligned
    /// with the trigger's left edge and `offset` px below it — the old
    /// UI's radix `DropdownMenuContent` (`side="bottom" align="start"
    /// sideOffset={4}`). The menu flips above the trigger when it does
    /// not fit below (gpui's `Anchored` collision handling, radix-like).
    /// Takes precedence over [`ContextMenu::open_at`].
    pub fn open_below(mut self, trigger: Bounds<Pixels>, offset: Pixels) -> Self {
        self.open_below = Some((trigger, offset));
        self
    }

    /// Width-matches the menu panel to `width` px — the old radix
    /// `Select` content matches its trigger's width (select.tsx); the
    /// dropdown menus stay content-sized.
    pub fn menu_width(mut self, width: Pixels) -> Self {
        self.menu_width = Some(width);
        self
    }

    pub fn on_open_change(
        mut self,
        on_open_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open_change = Some(Rc::new(on_open_change));
        self
    }

    /// Anchor keyboard activation below its trigger and pointer activation at the press.
    pub fn position_from_event(event: &ClickEvent) -> Option<Point<Pixels>> {
        match event {
            ClickEvent::Mouse(mouse) => Some(mouse.down.position),
            _ => Some(event.position()),
        }
    }

    /// Renders the menu from theme tokens only (nothing when closed).
    /// [`ContextMenu::open_below`] takes precedence over
    /// [`ContextMenu::open_at`].
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let mut menu_host = div().id(ElementId::Name(self.name.clone()));

        if self.open_below.is_none() && self.open_at.is_none() {
            return menu_host;
        }

        // Selecting runs the item's action, then closes; Escape and an
        // outside pointer-down close the same way. No focus restore — the
        // context menu's trigger region belongs to the host.
        let items = Rc::new(self.items);
        let items_menu = Rc::clone(&items);
        let (on_pick, on_escape) = menu_callbacks(items, &self.on_open_change, None);
        let menu = menu_panel_sized(
            &self.name,
            &items_menu,
            self.item_handles,
            on_pick,
            on_escape,
            theme,
            self.menu_width,
        );

        if let Some((target, offset)) = self.open_below {
            // Below the trigger's bottom-left corner, offset down — the
            // old radix `side="bottom" align="start"`; gpui's `Anchored`
            // flips it above the trigger when it does not fit below.
            menu_host = menu_host.child(gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .attach(target, gpui::Anchor::BottomLeft)
                    .anchor(gpui::Anchor::TopLeft)
                    .offset(point(px(0.0), offset))
                    .child(menu),
            ));
        } else if let Some(position) = self.open_at {
            menu_host = menu_host.child(gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .position(position)
                    .anchor(gpui::Anchor::TopLeft)
                    .child(menu),
            ));
        }

        menu_host
    }
}

/// Convenience for hosts: the `on_aux_click` listener that opens the menu
/// at the pointer. `on_open(Some(position))` records the position in the
/// host state.
pub fn aux_click_listener(
    on_open: impl Fn(Option<Point<Pixels>>, &mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on_open = Rc::new(on_open);
    move |event: &ClickEvent, window, cx| {
        on_open(ContextMenu::position_from_event(event), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::point;
    #[cfg(target_os = "linux")]
    use crate::widgets::test_support::{assert_pixel_near, capture_widget, parse_hex};
    use gpui::{IntoElement, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext};
    #[cfg(target_os = "linux")]
    use gpui::{Size, px};
    use std::cell::RefCell;

    /// Host view: a full-size right-click target plus the context menu at
    /// the recorded position (the real host loop).
    struct ContextMenuHost {
        theme: &'static Theme,
        menu_pos: Option<Point<Pixels>>,
        handles: Vec<FocusHandle>,
        picks: Rc<RefCell<Vec<usize>>>,
    }

    impl ContextMenuHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                menu_pos: None,
                handles: (0..2).map(|_| cx.focus_handle()).collect(),
                picks: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Render for ContextMenuHost {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let picks = Rc::clone(&self.picks);
            let picks_delete = Rc::clone(&self.picks);
            let entity = cx.entity();
            let entity_menu = cx.entity();
            let handles = self.handles.clone();
            let items = vec![
                MenuItem::new("Copy").on_select(move |_, _| picks.borrow_mut().push(0)),
                MenuItem::new("Delete")
                    .destructive()
                    .on_select(move |_, _| picks_delete.borrow_mut().push(1)),
            ];
            div()
                .size_full()
                .bg(gpui::rgb(0x2094f3))
                .child(
                    div()
                        .id("host-ctx-trigger")
                        .size_full()
                        .on_aux_click(aux_click_listener(move |pos, _, cx| {
                            cx.update_entity(&entity, move |host, _| host.menu_pos = pos);
                        })),
                )
                .child(
                    ContextMenu::new("host-context-menu", items, &handles)
                        .open_at(self.menu_pos)
                        .on_open_change(move |open, _, cx| {
                            if !open {
                                cx.update_entity(&entity_menu, move |host, _| host.menu_pos = None);
                            }
                        })
                        .build(self.theme),
                )
        }
    }

    #[cfg(target_os = "linux")]
    fn window_size() -> Size<gpui::Pixels> {
        Size {
            width: px(240.0),
            height: px(200.0),
        }
    }

    /// Open at the anchor: the panel paints `--popover` inside its
    /// `--border` edge, in both themes.
    #[cfg(target_os = "linux")]
    #[test]
    fn open_context_menu_paints_panel_tokens_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|cx| {
                        let mut host = ContextMenuHost::new(theme, cx);
                        host.menu_pos = Some(point(60.0, 40.0));
                        host
                    })
                },
                window_size(),
            );
            // Menu top-left at (60,40): border 1px, padding 4px — the
            // padding area paints the popover token. The probe stays below
            // the 10px rounded-corner cutout (radius-md) and left of the
            // first row, which starts at x=64.
            assert_pixel_near(
                &img,
                63,
                60,
                parse_hex(if dark { "#1e1e24" } else { "#ffffff" }),
                2,
                &format!("menu background in dark={dark}"),
            );
            // Outside the menu: page color.
            assert_pixel_near(&img, 200, 160, parse_hex("#2094f3"), 2, "page outside menu");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closed_context_menu_renders_nothing() {
        let img = capture_widget(
            |_, app| app.new(|cx| ContextMenuHost::new(Theme::light(), cx)),
            window_size(),
        );
        assert_pixel_near(
            &img,
            120,
            100,
            parse_hex("#2094f3"),
            2,
            "page only when closed",
        );
    }

    #[gpui::test]
    async fn right_click_opens_menu_at_pointer_and_escape_closes(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| ContextMenuHost::new(Theme::light(), cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        // Right-click at (80,60): the menu opens there.
        let modifiers = Modifiers::default();
        cx.simulate_mouse_down(point(80.0, 60.0), MouseButton::Right, modifiers);
        cx.simulate_mouse_up(point(80.0, 60.0), MouseButton::Right, modifiers);
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity.read(cx).menu_pos)
                .unwrap(),
            Some(point(80.0, 60.0)),
            "right click must open the menu at the pointer"
        );

        // A left click on the page (outside the menu) dismisses it — the
        // radix `DismissableLayer` closes on any outside pointer-down
        // (opening stays aux-click-only, radix `onContextMenu`).
        cx.simulate_click(point(220.0, 180.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity.read(cx).menu_pos)
                .unwrap(),
            None,
            "an outside pointer-down must dismiss the context menu"
        );

        // Escape closes while an item is focused.
        cx.simulate_mouse_down(point(80.0, 60.0), MouseButton::Right, modifiers);
        cx.simulate_mouse_up(point(80.0, 60.0), MouseButton::Right, modifiers);
        cx.run_until_parked();
        let handle = cx
            .read_window(&window, |entity, cx| entity.read(cx).handles[0].clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&handle, app);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(
            cx.read_window(&window, |entity, cx| entity.read(cx).menu_pos)
                .unwrap(),
            None,
            "escape must close the menu"
        );
    }

    #[test]
    fn position_from_event_extracts_pointer_position() {
        let event = ClickEvent::Mouse(gpui::MouseClickEvent {
            down: gpui::MouseDownEvent {
                position: point(12.0, 34.0),
                modifiers: Modifiers::default(),
                button: MouseButton::Right,
                click_count: 1,
                first_mouse: false,
            },
            up: gpui::MouseUpEvent {
                position: point(12.0, 34.0),
                modifiers: Modifiers::default(),
                button: MouseButton::Right,
                click_count: 1,
            },
        });
        assert_eq!(
            ContextMenu::position_from_event(&event),
            Some(point(12.0, 34.0))
        );
    }

    /// [`ContextMenu::open_below`] anchors the panel below the trigger's
    /// bottom-left corner plus the offset — the old radix
    /// `side="bottom" align="start" sideOffset={4}` — instead of at the
    /// pointer.
    #[cfg(target_os = "linux")]
    #[test]
    fn open_below_anchors_under_the_trigger_bounds() {
        let theme = Theme::light();
        let img = capture_widget(
            |_, app| app.new(|cx| BelowHost::new(theme, cx)),
            window_size(),
        );
        // Trigger bounds (20,60) 100×36 + 4px offset → the panel's
        // top-left lands at (20,100): border 1px, padding 4px — (23,120)
        // sits in the padding band left of the first row: popover token.
        assert_pixel_near(
            &img,
            23,
            120,
            parse_hex("#ffffff"),
            2,
            "panel below the trigger",
        );
        // The pointer-position spot stays page (the menu did not anchor
        // at a pointer).
        assert_pixel_near(
            &img,
            60,
            40,
            parse_hex("#2094f3"),
            2,
            "no pointer anchoring",
        );
    }

    /// Host view: the menu opened via [`ContextMenu::open_below`] under a
    /// fixed trigger bounds (20,60) 100×36.
    #[cfg(target_os = "linux")]
    struct BelowHost {
        theme: &'static Theme,
        handles: Vec<FocusHandle>,
    }

    #[cfg(target_os = "linux")]
    impl BelowHost {
        fn new(theme: &'static Theme, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                handles: (0..2).map(|_| cx.focus_handle()).collect(),
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl Render for BelowHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let handles = self.handles.clone();
            let items = vec![MenuItem::new("Copy"), MenuItem::new("Delete")];
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                ContextMenu::new("below-context-menu", items, &handles)
                    .open_below(
                        Bounds {
                            origin: point(20.0, 60.0),
                            size: Size {
                                width: px(100.0),
                                height: px(36.0),
                            },
                        },
                        px(4.0),
                    )
                    .build(self.theme),
            )
        }
    }
}
