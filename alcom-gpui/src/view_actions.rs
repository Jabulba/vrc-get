/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Menu callbacks update the current workspace through a weak entity handle.

use gpui::{App, ClickEvent, Context, WeakEntity, Window};

use crate::{manage::view::ManageScreen, projects_view::ProjectsView};

pub fn on_manage_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut ManageScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_, _, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                if let Some(screen) = view.manage.as_mut() {
                    action(screen, cx);
                }
            });
        }
    }
}

pub fn on_view_action(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut ProjectsView, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_window, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                action(view, cx);
            });
        }
    }
}

/// The bool-first open-change/checkbox family's view-level core: upgrade →
/// update → screen action against the whole root entity, with the next
/// open state (or checked value) passed through first.
///
/// The returned closure has the hook shape the kit's dropdowns and
/// checkboxes take ([`crate::widgets::BoolAction`]'s signature).
pub fn on_view_open_change(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(bool, &mut ProjectsView, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |open, _window, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                action(open, view, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::LogScreen;
    use crate::test_support::test_env;

    use gpui::{AppContext, TestAppContext};
    use std::cell::Cell;
    use std::rc::Rc;

    /// Fires one hook invocation with the `Window` + `App` pair gpui hands
    /// event handlers, through a throwaway empty window: the cores return
    /// the closure shape the kit's hooks take, so the tests drive them the
    /// way the widgets do.
    fn fire(cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        let vtc = cx.add_empty_window();
        vtc.update(f);
    }

    /// The click family's contract at the module boundary: the per-screen
    /// wrapper upgrades the weak handle, updates the root entity, runs the
    /// screen guard, and runs the screen action against the showing screen
    /// with a usable `Context` (the action's `cx.notify()` lands — the
    /// notify decision belongs to the action, never the core). The
    /// ceremony stays inert when the screen is closed or the root entity
    /// is gone.
    #[gpui::test]
    async fn click_family_runs_the_action_and_guards_a_closed_screen(cx: &mut TestAppContext) {
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));

        // The positive leg: with the manage screen showing, the ceremony
        // reaches the screen and the action mutates it.
        view.update(cx, |view, _| {
            view.manage = Some(ManageScreen::new(
                "/home/tester/Projects/AvatarWorld".to_string(),
                env.clone(),
            ));
        });
        let weak = view.downgrade();
        let runs = Rc::new(Cell::new(0));
        let counter = Rc::clone(&runs);
        let callback = on_manage_click(&weak, move |manage, cx| {
            manage.search = "clicked".to_string();
            cx.notify();
            counter.set(counter.get() + 1);
        });
        fire(cx, |window, app| {
            callback(&ClickEvent::default(), window, app);
        });
        assert_eq!(runs.get(), 1, "the screen action must run exactly once");
        assert_eq!(
            view.read_with(cx, |view, _| {
                view.manage.as_ref().expect("screen showing").search.clone()
            }),
            "clicked",
            "the action must mutate the showing screen"
        );

        // The screen-guard leg: with no manage screen showing, `ScreenOf`
        // returns `None` and the action never runs.
        view.update(cx, |view, _| {
            view.manage = None;
        });
        fire(cx, |window, app| {
            callback(&ClickEvent::default(), window, app);
        });
        assert_eq!(
            runs.get(),
            1,
            "the screen guard must keep the action off a closed screen"
        );

        // The upgrade leg's failure path: once the root entity is gone the
        // ceremony stays inert — no panic, no action.
        drop(view);
        fire(cx, |window, app| {
            callback(&ClickEvent::default(), window, app);
        });
        assert_eq!(runs.get(), 1, "a dead root entity must not run the action");
    }

    /// The two-arg family's contract at the module boundary: the
    /// view-level core upgrades the weak handle and updates the root
    /// entity; the action's call-site `as_mut` guard (this family keeps
    /// its guard at the call site — wrapper style (a)) sees the screen
    /// state, and the action notifies through the passed-through
    /// `Context`.
    #[gpui::test]
    async fn two_arg_family_reaches_the_root_entity_and_its_guard(cx: &mut TestAppContext) {
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.logs = Some(LogScreen::new(env.clone()));
        });
        let weak = view.downgrade();
        let runs = Rc::new(Cell::new(0));
        let counter = Rc::clone(&runs);
        // The call-site pattern the core serves — the logs' level
        // dropdown: guard with `as_mut`, mutate, notify outside the guard.
        let callback = on_view_action(&weak, move |view, cx| {
            if let Some(logs) = view.logs.as_mut() {
                logs.toggle_auto_scroll();
                counter.set(counter.get() + 1);
            }
            cx.notify();
        });
        fire(cx, |window, app| {
            callback(window, app);
        });
        assert_eq!(runs.get(), 1, "the action must run exactly once");
        assert!(
            !view.read_with(cx, |view, _| {
                view.logs.as_ref().expect("screen showing").auto_scroll()
            }),
            "the guarded mutation must land on the showing screen"
        );

        // The call-site guard leg: with no logs screen showing, the
        // action's `as_mut` guard skips the mutation — while the ceremony
        // itself stays alive (no panic) for the root-entity notify.
        view.update(cx, |view, _| {
            view.logs = None;
        });
        fire(cx, |window, app| {
            callback(window, app);
        });
        assert_eq!(
            runs.get(),
            1,
            "the call-site guard must keep the mutation off a closed screen"
        );
    }

    /// The bool-first family's contract at the module boundary: the
    /// view-level core upgrades the weak handle, updates the root entity,
    /// and carries the next open state through to the action, which
    /// guards with `as_mut` and notifies through the passed-through
    /// `Context`.
    #[gpui::test]
    async fn bool_first_family_carries_the_bool_and_guards_a_closed_screen(
        cx: &mut TestAppContext,
    ) {
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.logs = Some(LogScreen::new(env.clone()));
        });
        let weak = view.downgrade();
        let runs = Rc::new(Cell::new(0));
        let counter = Rc::clone(&runs);
        // The call-site pattern the core serves — the logs' level
        // dropdown: guard with `as_mut`, set the open state, notify
        // outside the guard.
        let callback = on_view_open_change(&weak, move |open, view, cx| {
            if let Some(logs) = view.logs.as_mut() {
                logs.set_level_menu_open(open);
                counter.set(counter.get() + 1);
            }
            cx.notify();
        });
        fire(cx, |window, app| {
            callback(true, window, app);
        });
        assert!(
            view.read_with(cx, |view, _| {
                view.logs
                    .as_ref()
                    .expect("screen showing")
                    .level_menu_open()
            }),
            "the open state must reach the showing screen"
        );
        fire(cx, |window, app| {
            callback(false, window, app);
        });
        assert!(
            !view.read_with(cx, |view, _| {
                view.logs
                    .as_ref()
                    .expect("screen showing")
                    .level_menu_open()
            }),
            "the open state must carry through every invocation"
        );
        assert_eq!(runs.get(), 2, "the action must run once per invocation");

        // The call-site guard leg: with no logs screen showing, the
        // action's `as_mut` guard skips the mutation.
        view.update(cx, |view, _| {
            view.logs = None;
        });
        fire(cx, |window, app| {
            callback(true, window, app);
        });
        assert_eq!(
            runs.get(),
            2,
            "the call-site guard must keep the mutation off a closed screen"
        );
    }
}
