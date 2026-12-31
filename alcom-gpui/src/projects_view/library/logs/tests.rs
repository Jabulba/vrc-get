// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{drive_until, seeded_projects, test_env};
use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, size};

pub(in crate::projects_view::library) fn entry(level: LogLevel, message: &str) -> LogEntry {
    serde_json::from_value(serde_json::json!({
        "time":"2026-12-30T13:41:36.123456Z[UTC]", "level":level, "message":message,
        "target":"vrc_get_vpm::environment::repo_holder", "gui_toast":false,
    }))
    .unwrap()
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let position = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    cx.simulate_click(position, Modifiers::default());
    cx.run_until_parked();
}

#[test]
fn search_highlights_use_original_utf8_offsets() {
    let text = "🤔 İndex Key / KEY";
    let hits = row::matches(text, "key");
    assert_eq!(&text[hits[0].clone()], "Key");
    assert_eq!(&text[hits[1].clone()], "KEY");
    assert_eq!(row::matches("a.b", "."), vec![1..2]);
    assert!(row::matches(text, "").is_empty());
}

#[gpui::test]
async fn search_fold_copy_and_reset(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let msg = "Refresh failed\nConnection timed out\nRetry later";
    let error = entry(LogLevel::Error, msg);
    let info = entry(LogLevel::Info, "Refresh started");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_logs(cx);
        v.logs.as_mut().unwrap().seed_for_capture(
            vec![info.clone(), error.clone(), error.clone()],
            LEVELS.to_vec(),
        );
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    click(cx, "log-details-1");
    view.read_with(cx, |v, _| {
        let s = &v.logs.as_ref().unwrap().session;
        assert!(s.is_expanded(1, msg));
        assert!(
            !s.is_expanded(2, msg),
            "identical timestamps stay independent"
        );
    });
    click(cx, "copy-log-1");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        error.to_string()
    );
    cx.simulate_click(point(px(350.), px(115.)), Modifiers::default());
    cx.simulate_input("TIMED OUT");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let s = &v.logs.as_ref().unwrap().session;
        assert_eq!(s.rows, [1, 2]);
        assert!(s.is_expanded(2, msg));
        assert_eq!(s.count(LogLevel::Info), 0);
    });
    click(cx, "log-details-2");
    view.read_with(cx, |v, _| {
        assert!(!v.logs.as_ref().unwrap().session.is_expanded(2, msg))
    });
    click(cx, "copy-logs");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        format!("{error}\n{error}")
    );
    click(cx, "log-Error");
    view.read_with(cx, |v, _| {
        let s = &v.logs.as_ref().unwrap().session;
        assert_eq!(s.count(LogLevel::Error), 2);
        assert!(s.rows.is_empty());
    });
    click(cx, "reset-logs");
    view.read_with(cx, |v, _| {
        let logs = v.logs.as_ref().unwrap();
        assert_eq!(logs.search(), "");
        assert_eq!(logs.session.rows, [0, 1, 2]);
        assert!(logs.session.is_expanded(1, msg));
        assert!(!logs.session.is_expanded(2, msg));
    });
    cx.simulate_input("other");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("started");
    click(cx, "copy-logs");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        info.to_string()
    );
    cx.simulate_keystrokes("escape");
    click(cx, "log-Info");
    click(cx, "log-Debug");
    drive_until(cx, "saved log levels", |_| {
        env.config.get().logs_level == [LogLevel::Warn, LogLevel::Error]
    });
}

#[gpui::test]
async fn scrolling_pauses_the_live_feed_until_jump(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_logs(cx);
        v.logs.as_mut().unwrap().seed_for_capture(
            vec![entry(LogLevel::Info, "waiting"); 2000],
            vec![LogLevel::Info],
        );
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let list = view.read_with(cx, |v, _| v.logs.as_ref().unwrap().session.list.clone());
    assert!(list.logical_scroll_top().item_ix > 1900);
    cx.simulate_event(ScrollEvent {
        position: point(px(800.), px(400.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(280.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let position = list.logical_scroll_top();
    view.update(cx, |v, cx| {
        assert!(!v.logs.as_ref().unwrap().auto_scroll());
        v.log_entry_event(entry(LogLevel::Debug, "hidden"), cx);
        v.log_entry_event(entry(LogLevel::Info, "new entry"), cx);
    });
    cx.run_until_parked();
    assert_eq!(list.logical_scroll_top(), position);
    view.read_with(cx, |v, _| {
        assert_eq!(v.logs.as_ref().unwrap().session.pending(), 1)
    });
    click(cx, "jump-to-latest");
    assert!(list.is_following_tail());
    assert!(list.logical_scroll_top().item_ix > position.item_ix);
    view.read_with(cx, |v, _| {
        assert_eq!(v.logs.as_ref().unwrap().session.pending(), 0)
    });
    click(cx, "log-auto-scroll");
    assert!(!list.is_following_tail());
    click(cx, "log-auto-scroll");
    assert!(list.is_following_tail());
    cx.simulate_click(point(px(800.), px(400.)), Modifiers::default());
    cx.simulate_keystrokes("home");
    assert_eq!(list.logical_scroll_top().item_ix, 0);
    cx.simulate_keystrokes("end");
    assert!(list.is_following_tail());
}

#[gpui::test]
async fn reopening_logs_keeps_pending_filters(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_logs(cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let guard = rt.block_on(env.config.load_mut()).unwrap();
    click(cx, "log-Error");
    let first = view.read_with(cx, |v, _| v.logs.as_ref().unwrap().levels().to_vec());
    assert_ne!(first, env.config.get().logs_level);
    view.update(cx, |v, cx| {
        v.open_projects(cx);
        v.open_logs(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.logs.as_ref().unwrap().levels(), first)
    });
    click(cx, "log-Info");
    let latest = view.read_with(cx, |v, _| v.logs.as_ref().unwrap().levels().to_vec());
    drop(guard);
    drive_until(cx, "save both filters", |_| {
        env.config.get().logs_level == latest
    });
}

#[gpui::test]
async fn translated_log_filters_fit_at_small_widths_and_still_filter_by_level(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_logs(cx);
        v.logs.as_mut().unwrap().seed_for_capture(
            vec![
                entry(LogLevel::Warn, "Warning text"),
                entry(LogLevel::Info, "Info text"),
            ],
            LEVELS.to_vec(),
        );
        v
    });
    for lang in Language::ALL {
        view.update(cx, |v, cx| {
            v.language = lang;
            cx.notify();
        });
        for width in [320., 460., 860.] {
            cx.simulate_resize(size(px(width), px(720.)));
            cx.run_until_parked();
            for (level, id) in
                LEVELS
                    .into_iter()
                    .zip(["log-Info", "log-Warn", "log-Error", "log-Debug"])
            {
                let bounds = cx.debug_bounds(id).unwrap();
                assert!(
                    bounds.left() >= px(0.) && bounds.right() <= px(width),
                    "{lang:?} {id} {bounds:?}"
                );
                let text = crate::logs::localized_level(level, lang);
                let measured = cx.update(|w, _| style::label_width(w, text, 12.));
                assert!(
                    bounds.size.width >= px(measured),
                    "{lang:?} {text} {bounds:?}"
                );
            }
        }
    }
    click(cx, "log-Warn");
    view.read_with(cx, |v, _| {
        let logs = v.logs.as_ref().unwrap();
        assert!(!logs.levels().contains(&LogLevel::Warn));
        assert!(logs.levels().contains(&LogLevel::Info));
    });
}
