/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Screen actions: the weak-entity ceremony, absorbed once (ticket #043 —
//! the expand step of #038 Card 2).
//!
//! Every UI event handler on the five screens wraps the same
//! [weak-entity ceremony] around a root-entity weak reference: upgrade the
//! handle, update the root entity, guard the screen field with `as_mut`,
//! run the screen action, notify. This module concentrates that ceremony
//! into one generic core per [event-hook family] — the signature shape the
//! widget kit's callbacks share. The kit's action-type aliases
//! ([`crate::widgets::ClickAction`], [`crate::widgets::WindowAction`],
//! [`crate::widgets::BoolAction`]) remain the canonical definitions of the
//! three signatures and are reused here read-only:
//!
//! - **Click** (~81 sites): `Fn(&ClickEvent, &mut Window, &mut App)` — the
//!   screen-level core [`on_screen_click`] over the [`ScreenOf`] trait,
//!   plus the five per-screen one-line wrappers; the root-entity and
//!   event-position click targets (edge shapes 5–6) run on the view-level
//!   core [`on_view_click`].
//! - **Two-arg select/close** (~32 sites): `Fn(&mut Window, &mut App)` —
//!   the view-level core [`on_view_action`].
//! - **Bool-first open-change/checkbox** (~12 sites):
//!   `Fn(bool, &mut Window, &mut App)` — the view-level core
//!   [`on_view_open_change`].
//!
//! # Wrapper style (a)
//!
//! The click family — the highest-volume family — gets per-screen
//! one-line wrappers ([`on_manage_click`] &c.) so call sites need no type
//! annotations. The two-arg and bool-first families mix screen-`as_mut`
//! targets with root-entity method targets (manage's menu arms call
//! `view.open_launch_options_dialog` directly; settings' two `on_select`
//! sites call view methods), so their cores are view-level: the action
//! receives the whole root entity and keeps its `as_mut` guard at the call
//! site.
//!
//! The click family's root-entity and event-position sites (edge shapes
//! 5–6 below) run on the view-level click core [`on_view_click`] for the
//! same reason — with the [`ClickEvent`] carried through for the
//! event-position sites.
//!
//! # Notify policy
//!
//! The cores never auto-notify. 13 of manage's 27 click closures are
//! deliberately notify-silent because their actions notify internally
//! (`request_operation`, `start_migration`, `apply_confirmed`); a forced
//! notify would not be behavior-preserving. Each core hands the action the
//! `Context`, and the screen action owns the notify decision.
//!
//! # Edge shapes — what the screen-level core cannot express
//!
//! The screen-level core's [`ScreenOf`] guard and its
//! `Fn(&mut S, &mut Context<ProjectsView>)` action signature cannot see
//! the root entity or the [`ClickEvent`]. Six site shapes fall outside
//! it — Card 2's batches and reviews (#046–#049) enumerated them, and
//! #062 split them into absorbed and hand-rolled:
//!
//! 1. **Drag/reorder** — the four-arg [`crate::widgets::ReorderAction`];
//!    hand-rolled: 1 site (the packages reorder list).
//! 2. **Modifiers-aware checkbox** — `on_change_with_modifiers`;
//!    hand-rolled: 1 site (manage's bulk checkbox).
//! 3. **Index-first hooks** — [`crate::widgets::IndexAction`]'s
//!    `Fn(usize, &mut Window, &mut App)` shape (select changes, the toast
//!    stack's close); hand-rolled: 7 sites (the create wizard's three
//!    picks, the grid's sort select, the settings surface — which serves
//!    setup too — and the toast stack ×2).
//! 4. **Async settle continuations** — hand-rolled by construction: they
//!    run on `AsyncApp` after a spawn, not on the window thread (52
//!    sites across projects_view.rs, manage/view.rs and manage/render.rs).
//! 5. **Event-position clicks** — the handler needs the [`ClickEvent`]
//!    (`ContextMenu::position_from_event`); absorbed by #062:
//!    [`on_view_click`] passes the event through (the packages chevron
//!    ×2 and the row-menu trigger).
//! 6. **Root-entity click targets** — the action mutates the root entity
//!    itself, not a screen; absorbed by #062: [`on_view_click`] hands the
//!    action the whole root entity (manage's back button, settings'
//!    alcom-card ×2, unity_dependency's accordion and copy button).
//!
//! Outside the hook families, app-level plumbing holds weak handles the
//! same way — the deep-link/log drain in `app.rs` and the OS-appearance
//! observer in projects_view.rs — no core applies to those. All 69
//! `cx.listener` sites hold the entity handle directly — 60 on the
//! ProjectsView root and its submodules, 8 in settings, 1 in logs; there
//! is no ceremony there for a core to absorb.
//!
//! # Example
//!
//! ```ignore
//! let weak = cx.entity().downgrade();
//! button.on_click(on_manage_click(&weak, |manage, cx| {
//!     manage.search.clear();
//!     cx.notify();
//! }));
//! back.on_click(on_view_click(&weak, |view, _event, cx| {
//!     view.manage = None;
//!     cx.notify();
//! }));
//! dropdown.on_select(on_view_action(&weak, |view, cx| {
//!     if let Some(packages) = view.packages.as_mut() {
//!         packages.select_tab(tab);
//!         cx.notify();
//!     }
//! }));
//! ```
//!
//! # Status
//!
//! The migration batches (#046–#049) landed: the screens' click,
//! select/close and open-change sites run through the cores above. #062
//! added the view-level click core ([`on_view_click`]) and absorbed the
//! root-entity and event-position click shapes (edge shapes 5–6); the
//! hand-rolled sites that remain are edge shapes 1–4. Ceremony-only
//! changes leave the parity suite's element trees byte-identical.

use gpui::{App, ClickEvent, Context, WeakEntity, Window};

use crate::logs::LogScreen;
use crate::manage::view::ManageScreen;
use crate::packages::PackagesScreen;
use crate::projects_view::ProjectsView;
use crate::settings::SettingsScreen;
use crate::setup::SetupScreen;

/// Maps the root entity to one of the five screens: the screen-guard half
/// of the weak-entity ceremony, one impl per screen.
pub trait ScreenOf {
    /// The screen `view` is showing, or `None` when it is not. The
    /// click-family cores run this guard before the screen action, so the
    /// action only ever sees a showing screen.
    fn screen_of(view: &mut ProjectsView) -> Option<&mut Self>;
}

impl ScreenOf for ManageScreen {
    fn screen_of(view: &mut ProjectsView) -> Option<&mut ManageScreen> {
        view.manage.as_mut()
    }
}

impl ScreenOf for PackagesScreen {
    fn screen_of(view: &mut ProjectsView) -> Option<&mut PackagesScreen> {
        view.packages.as_mut()
    }
}

impl ScreenOf for SettingsScreen {
    fn screen_of(view: &mut ProjectsView) -> Option<&mut SettingsScreen> {
        view.settings_form_mut()
    }
}

impl ScreenOf for SetupScreen {
    fn screen_of(view: &mut ProjectsView) -> Option<&mut SetupScreen> {
        view.setup.as_mut()
    }
}

impl ScreenOf for LogScreen {
    fn screen_of(view: &mut ProjectsView) -> Option<&mut LogScreen> {
        view.logs.as_mut()
    }
}

/// The click family's screen-level core: upgrade → update → [`ScreenOf`]
/// screen guard → screen action, with the root entity's `Context` passed
/// through to the action (the notify policy lives in the module docs).
///
/// The returned closure has the hook shape the kit's buttons take
/// ([`crate::widgets::ClickAction`]'s signature); the five per-screen
/// wrappers below exist so call sites need no type annotations.
pub fn on_screen_click<S: ScreenOf>(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut S, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_, _, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                if let Some(screen) = S::screen_of(view) {
                    action(screen, cx);
                }
            });
        }
    }
}

/// The click family's view-level core: upgrade → update → the root-entity
/// action, with the [`ClickEvent`] carried through. This core serves the
/// click sites the screen-level core cannot express: root-entity targets
/// (the action mutates the root entity itself — manage's back button, the
/// settings alcom-card's two method calls) and event-position sites (the
/// packages context-menu triggers read the pointer position off the
/// event). The screen-`as_mut` guard stays at the call site, mirroring
/// the two-arg and bool-first cores.
///
/// The returned closure has the hook shape the kit's buttons take
/// ([`crate::widgets::ClickAction`]'s signature).
pub fn on_view_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut ProjectsView, &ClickEvent, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |event, _window, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                action(view, event, cx);
            });
        }
    }
}

/// The two-arg select/close family's view-level core: upgrade → update →
/// screen action against the whole root entity. This family's sites mix
/// screen-`as_mut` targets with root-entity method targets, so the action
/// keeps its `as_mut` guard at the call site.
///
/// The returned closure has the hook shape the kit's dropdowns and dialogs
/// take ([`crate::widgets::WindowAction`]'s signature).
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

/// [`on_screen_click`] for the manage screen — the one-line wrapper the
/// manage click sites use.
pub fn on_manage_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut ManageScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on_screen_click(weak, action)
}

/// [`on_screen_click`] for the packages screen — the one-line wrapper the
/// packages click sites use.
pub fn on_packages_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut PackagesScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on_screen_click(weak, action)
}

/// [`on_screen_click`] for the settings screen — the one-line wrapper the
/// settings click sites use.
pub fn on_settings_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut SettingsScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on_screen_click(weak, action)
}

/// [`on_screen_click`] for the setup screen — the one-line wrapper the
/// setup click sites use.
pub fn on_setup_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut SetupScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on_screen_click(weak, action)
}

/// [`on_screen_click`] for the logs screen — the one-line wrapper the
/// logs click sites use.
pub fn on_logs_click(
    weak: &WeakEntity<ProjectsView>,
    action: impl Fn(&mut LogScreen, &mut Context<ProjectsView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on_screen_click(weak, action)
}

#[cfg(test)]
mod tests {
    use super::*;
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

    /// The click family's view-level core contract (#062): upgrade →
    /// update → the root-entity action, with the `ClickEvent` carried
    /// through — the ceremony the screen-level core cannot serve (edge
    /// shapes 5–6: root-entity targets, event-position sites). The
    /// ceremony stays inert when the root entity is gone.
    #[gpui::test]
    async fn view_click_family_reaches_the_root_entity_and_carries_the_event(
        cx: &mut TestAppContext,
    ) {
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.manage = Some(ManageScreen::new(
                "/home/tester/Projects/AvatarWorld".to_string(),
                env.clone(),
            ));
        });
        let weak = view.downgrade();
        let runs = Rc::new(Cell::new(0));
        let counter = Rc::clone(&runs);
        let saw_mouse = Rc::new(Cell::new(false));
        let saw = Rc::clone(&saw_mouse);
        // The call-site pattern the core serves — the manage back button:
        // the action targets the root entity itself, and the
        // event-position sites read the pointer position off the event
        // the same way.
        let callback = on_view_click(&weak, move |view, event, cx| {
            view.manage = None;
            saw.set(matches!(event, ClickEvent::Mouse(_)));
            counter.set(counter.get() + 1);
            cx.notify();
        });
        let event = ClickEvent::Mouse(Default::default());
        fire(cx, |window, app| {
            callback(&event, window, app);
        });
        assert_eq!(runs.get(), 1, "the action must run exactly once");
        assert!(
            saw_mouse.get(),
            "the action must carry the ClickEvent through"
        );
        assert!(
            view.read_with(cx, |view, _| view.manage.is_none()),
            "the action must mutate the root entity"
        );

        // The upgrade leg's failure path: once the root entity is gone the
        // ceremony stays inert — no panic, no action.
        drop(view);
        fire(cx, |window, app| {
            callback(&event, window, app);
        });
        assert_eq!(runs.get(), 1, "a dead root entity must not run the action");
    }
}
