// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{KeyUpEvent, Keystroke, PlatformInput, VisualTestContext};
use serde_json::Value;

pub(in crate::projects_view::library) fn tree(cx: &mut VisualTestContext) -> Value {
    cx.update(|w, _| serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap())
}

fn assert_labels(t: &Value) {
    for node in t["nodes"].as_object().unwrap().values() {
        if node["aria"]["on_action"].is_array() {
            assert!(
                node["aria"]["label"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
                "Unnamed control at {} ({})",
                node["source_location"],
                node["element_id"]
            );
        }
    }
}

pub(in crate::projects_view::library) fn check_controls(cx: &mut VisualTestContext) {
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let t = tree(cx);
    assert!(t["frame"]["tab_stop_count"].as_u64().unwrap() > 0);
    assert_labels(&t);
}

pub(in crate::projects_view::library) fn focused(cx: &mut VisualTestContext) -> Value {
    let t = tree(cx);
    t["nodes"][t["gpui_focus"].as_str().unwrap_or_default()]["aria"].clone()
}

pub(in crate::projects_view::library) fn tab_to(cx: &mut VisualTestContext, label: &str) {
    let count = tree(cx)["frame"]["tab_stop_count"].as_u64().unwrap();
    for _ in 0..count {
        cx.simulate_keystrokes("tab");
        if focused(cx)["label"] == label {
            return;
        }
    }
    panic!("Could not reach {label} with Tab");
}

// simulate_keystrokes sends only key-down. GPUI clicks on release.
pub(in crate::projects_view::library) fn press(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.update(|w, app| {
        w.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse(key).unwrap(),
            }),
            app,
        );
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn keyboard_navigation_starts_without_a_click_and_operates_the_rail(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| library_view(env));
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx)["label"], "Collapse sidebar");
    press(cx, "space");
    assert_eq!(focused(cx)["label"], "Expand sidebar");
    cx.simulate_keystrokes("tab tab shift-tab");
    assert_eq!(focused(cx)["label"], "Projects");
    assert_eq!(focused(cx)["selected"], true);
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx)["label"], "Favorites");
    press(cx, "enter");
    view.read_with(cx, |v, _| assert!(v.library.favorites));
    tab_to(cx, "Search projects");
    assert_eq!(focused(cx)["role"], "SearchInput");
    cx.simulate_input("Cool");
    assert_eq!(focused(cx)["value"], "Cool");
    cx.simulate_keystrokes("escape escape tab");
    assert_eq!(focused(cx)["label"], "Expand sidebar");
}

#[gpui::test]
async fn keyboard_navigation_stays_inside_display_and_returns_to_the_trigger(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (_, cx) = cx.add_window_view(|_, _| library_view(env));
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    tab_to(cx, "Display options");
    press(cx, "enter");
    cx.simulate_resize(size(px(1280.), px(285.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(cx)["label"], "Reset appearance");
    let reset = cx.debug_bounds("reset-display").unwrap();
    assert!(reset.bottom() <= px(285.), "Offscreen reset: {reset:?}");
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx)["label"], "Close display options");
    tab_to(cx, "Project covers");
    assert_eq!(focused(cx)["role"], "Switch");
    let old = focused(cx)["toggled"].clone();
    press(cx, "space");
    assert_ne!(focused(cx)["toggled"], old);
    cx.simulate_keystrokes("escape");
    assert_eq!(focused(cx)["label"], "Display options");
    assert_eq!(focused(cx)["expanded"], false);
}

#[gpui::test]
async fn scaled_library_exposes_named_controls_and_preserves_focus(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    for mode in [LibraryView::Gallery, LibraryView::List, LibraryView::Split] {
        let (_, cx) = cx.add_window_view(|_, _| {
            let mut v = library_view(env.clone());
            v.library.prefs.view = mode;
            v
        });
        cx.simulate_accessibility_activation();
        for (width, height) in [(1280., 800.), (900., 600.), (620., 660.), (390., 650.)] {
            cx.simulate_resize(size(px(width), px(height)));
            cx.run_until_parked();
            tab_to(cx, "Search projects");
            let bounds = cx.debug_bounds("alcom-projects-search").unwrap();
            assert!(
                bounds.left() >= px(0.)
                    && bounds.right() <= px(width)
                    && bounds.size.width >= px(96.),
                "{bounds:?} at {width}"
            );
            for scale in [1., 1.25, 1.5, 2.] {
                cx.simulate_scale_factor_change(scale);
                cx.run_until_parked();
                let t = tree(cx);
                assert_eq!(t["frame"]["scale_factor"], scale);
                assert_eq!(focused(cx)["label"], "Search projects");
                // Fractional DPI changes glyph widths and pixel snapping. Check the
                // fixed edges and the available typing area, not exact text metrics.
                let actual = cx.debug_bounds("alcom-projects-search").unwrap();
                assert!(
                    actual.left() >= px(0.)
                        && actual.right() <= px(width)
                        && actual.size.width >= px(96.)
                );
                for delta in [
                    actual.size.height - bounds.size.height,
                    actual.top() - bounds.top(),
                ] {
                    assert!(delta.abs() <= px(2.), "{actual:?} vs {bounds:?} at {scale}");
                }
                assert_labels(&t);
            }
        }
    }
}

#[gpui::test]
async fn keyboard_navigation_reaches_offscreen_projects_and_opens_their_actions(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    for mode in [LibraryView::Gallery, LibraryView::List, LibraryView::Split] {
        let (view, cx) = cx.add_window_view(|_, _| long_library(env.clone(), mode));
        cx.simulate_resize(size(px(950.), px(580.)));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        tab_to(cx, "Search projects");
        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("end");
        view.read_with(cx, |v, _| {
            assert_eq!(v.library.selected.as_deref(), Some("/projects/100"))
        });
        let last = cx.debug_bounds("project-/projects/100").unwrap();
        assert!(
            last.bottom() <= px(580.) && last.right() <= px(950.),
            "{mode:?}: {last:?}"
        );
        cx.simulate_keystrokes("shift-f10");
        view.read_with(cx, |v, _| {
            assert!(matches!(&v.open_menu,Some((p,Some(_))) if p=="/projects/100"))
        });
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |v, _| assert!(v.open_menu.is_none()));
        cx.simulate_keystrokes("home");
        view.read_with(cx, |v, _| {
            assert_eq!(v.library.selected.as_deref(), Some("/projects/0"))
        });
        assert!(cx.debug_bounds("project-/projects/100").is_none());
    }
}

#[gpui::test]
async fn keyboard_sort_menu_accepts_arrow_keys_and_returns_focus(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| library_view(env));
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    tab_to(cx, "Sort by Last Modified, descending");
    press(cx, "enter");
    assert_eq!(focused(cx)["role"], "MenuItem");
    cx.simulate_keystrokes("end");
    assert_eq!(focused(cx)["label"], "Sort ascending");
    press(cx, "enter");
    assert_eq!(focused(cx)["label"], "Sort by Last Modified, ascending");
    view.read_with(cx, |v, _| assert!(v.library.menu.is_none()));
}
