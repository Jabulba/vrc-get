/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was distributed under the License.
 */

//! The log viewer's contracts (ticket #018): the old UI's
//! `app/_main/log/index.tsx` + `-logs-list-card.tsx` filter, time format,
//! level-toggle mutation, and auto-scroll semantics, checked against the
//! old markup's behavior.

use super::*;
use crate::test_support::test_env;
use jiff::ZonedDateTime;
use std::time::Duration;

/// Annotates a fixture time — [`annotate_utc_zone`] is the canonical
/// conversion (it documents the jiff zone-bracket quirk once).
fn annotated(time: &str) -> String {
    annotate_utc_zone(time)
}

/// Builds an entry the way the harness's fixtures carry them: the old
/// `LogEntry`'s serde shape (RFC 3339 time, the TS enum variant name).
fn entry_at(time: &str, level: LogLevel, message: &str) -> LogEntry {
    let time = annotated(time);
    serde_json::from_str(&format!(
        r#"{{"time":"{time}","level":"{level:?}","target":"test","message":"{message}"}}"#
    ))
    .unwrap()
}

/// The old `getFontColorClass`'s sibling: the table and menu render the
/// LogLevel's TypeScript enum variant name, not the file-log `Display`.
#[test]
fn level_names_are_the_ts_enum_values() {
    assert_eq!(level_name(LogLevel::Info), "Info");
    assert_eq!(level_name(LogLevel::Warn), "Warn");
    assert_eq!(level_name(LogLevel::Error), "Error");
    assert_eq!(level_name(LogLevel::Debug), "Debug");
    assert_eq!(level_name(LogLevel::Trace), "Trace");
}

/// The old `formatDate`: `new Date(time).toLocaleString()` under the
/// harness's pinned `en-US` locale (`capture.mjs`'s `LOCALE`).
#[test]
fn time_format_matches_to_locale_string() {
    let cases = [
        ("2026-06-15T11:58:00Z", "6/15/2026, 11:58:00 AM"),
        ("2026-06-15T11:59:30Z", "6/15/2026, 11:59:30 AM"),
        // Midnight and noon render 12, not 0 / 24.
        ("2026-06-15T00:30:00Z", "6/15/2026, 12:30:00 AM"),
        ("2026-06-15T12:00:00Z", "6/15/2026, 12:00:00 PM"),
        ("2026-12-31T23:59:59Z", "12/31/2026, 11:59:59 PM"),
        // Month and day carry no leading zero.
        ("2026-01-05T09:05:03Z", "1/5/2026, 9:05:03 AM"),
    ];
    for (input, expected) in cases {
        let time: ZonedDateTime = annotated(input).parse().unwrap();
        assert_eq!(format_log_time(&time), expected, "input {input}");
    }
}

/// The old `logsShown` predicate: the message contains the search
/// (case-insensitively) AND the entry's level is in the filter list.
#[test]
fn visibility_matches_the_old_filter() {
    let levels = [
        LogLevel::Debug,
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
    ];
    // The old fixture's entries are all visible with an empty search.
    assert!(log_entry_visible(
        "ALCOM started",
        LogLevel::Info,
        "",
        &levels
    ));
    assert!(log_entry_visible(
        "Unity Hub not found at /opt/unity-hub",
        LogLevel::Warn,
        "",
        &levels
    ));
    // The search matches the message only, case-insensitively, as a
    // substring.
    assert!(log_entry_visible(
        "Unity Hub not found at /opt/unity-hub",
        LogLevel::Warn,
        "unity hub",
        &levels
    ));
    assert!(log_entry_visible(
        "Unity Hub not found at /opt/unity-hub",
        LogLevel::Warn,
        "UNITY HUB",
        &levels
    ));
    assert!(!log_entry_visible(
        "Unity Hub not found at /opt/unity-hub",
        LogLevel::Warn,
        "metasearch",
        &levels
    ));
    // A level outside the filter is hidden even when the search matches.
    assert!(!log_entry_visible(
        "failed",
        LogLevel::Error,
        "failed",
        &levels[..1]
    ));
    // The filter is the config list verbatim: any level it carries shows.
    assert!(log_entry_visible(
        "trace msg",
        LogLevel::Trace,
        "",
        &[LogLevel::Trace]
    ));
}

/// The old `LogLevelMenuItem`'s `onChange`: remove when selected, append
/// when not (the old `[...shouldShowLogLevel, logLevel]`).
#[test]
fn toggled_levels_matches_the_old_computation() {
    let levels = [
        LogLevel::Debug,
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
    ];
    assert_eq!(
        toggled_levels(&levels, LogLevel::Warn),
        vec![LogLevel::Debug, LogLevel::Error, LogLevel::Info]
    );
    assert_eq!(
        toggled_levels(&levels, LogLevel::Trace),
        vec![
            LogLevel::Debug,
            LogLevel::Error,
            LogLevel::Warn,
            LogLevel::Info,
            LogLevel::Trace
        ]
    );
    // Toggling twice is the identity.
    let once = toggled_levels(&levels, LogLevel::Info);
    assert_eq!(toggled_levels(&once, LogLevel::Info), levels);
}

/// The old `isLong` and its `details` split: three or more lines collapse;
/// the summary shows the first line, the body the rest.
#[test]
fn long_message_split_matches_the_old_details() {
    assert!(!message_is_long("one line"));
    assert!(!message_is_long("two\nlines"));
    assert!(message_is_long("one\ntwo\nthree"));
    let message = "first\nsecond\nthird";
    assert_eq!(message_first_line(message), "first");
    assert_eq!(message_rest(message), "second\nthird");
    // A single line's rest is empty (the old `splice(1, Infinity)`).
    assert_eq!(message_rest("only"), "");
}

/// The old auto-scroll effect's near-bottom formula:
/// `scrollHeight - (scrollTop + clientHeight) < 50`.
#[test]
fn near_bottom_matches_the_old_formula() {
    assert!(is_near_bottom(1000.0, 500.0, 480.0)); // 20px from the bottom.
    assert!(is_near_bottom(1000.0, 471.0, 480.0)); // exactly 49px: near.
    assert!(!is_near_bottom(1000.0, 470.0, 480.0)); // exactly 50px: not.
    assert!(!is_near_bottom(1000.0, 0.0, 480.0));
    // An empty list (content fits) is always near the bottom.
    assert!(is_near_bottom(480.0, 0.0, 480.0));
}

/// The old mount state: an empty search, the config's level list, the
/// sessionStorage fallback (`true`), and the ring buffer as the entry
/// snapshot.
#[test]
fn log_screen_defaults_match_the_old_mount() {
    let (env, _dir, _runtime) = test_env();
    let buffer = alcom_core::logging::get_log_entries();
    let screen = LogScreen::new(env);
    assert_eq!(screen.search(), "");
    assert_eq!(
        screen.levels(),
        vec![
            LogLevel::Debug,
            LogLevel::Error,
            LogLevel::Warn,
            LogLevel::Info
        ]
    );
    assert!(screen.auto_scroll());
    assert!(!screen.level_menu_open());
    assert_eq!(screen.entries().len(), buffer.len());
}

/// The old mutation's optimistic update: the filter list changes the
/// instant the menu item toggles.
#[test]
fn level_toggle_is_optimistic() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = LogScreen::new(env);
    let before = screen.levels().to_vec();
    screen.toggle_level(LogLevel::Trace);
    assert!(screen.levels().contains(&LogLevel::Trace));
    assert_eq!(screen.levels().len(), before.len() + 1);
    // Toggling again removes it.
    screen.toggle_level(LogLevel::Trace);
    assert_eq!(screen.levels(), &before);
}

/// A landed write settles silently: the persisted config carries the new
/// list, and the drain raises no error (the old `onSettled` reload reads
/// the same value back).
#[test]
fn level_toggle_persists_to_config() {
    let (env, _dir, runtime) = test_env();
    let mut screen = LogScreen::new(env.clone());
    screen.toggle_level(LogLevel::Trace);
    runtime.block_on(async {
        while !screen.writes.is_empty() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    assert!(env.config.get().logs_level.contains(&LogLevel::Trace));
    // The success path raises nothing.
    assert!(screen.drain().is_empty());
}

/// The old mutation's `onError`: a failed write rolls the optimistic list
/// back, logs the error (the old `console.error`), and throws.
#[test]
fn failed_level_write_rolls_back_and_throws() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = LogScreen::new(env);
    let before = screen.levels().to_vec();
    screen.toggle_level(LogLevel::Trace);
    assert!(screen.levels().contains(&LogLevel::Trace));

    // Replace the in-flight write with a fabricated failing one: the
    // screen's drain applies the old `onError` to it.
    screen.writes.clear();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    screen.writes.push_back(PendingWrite {
        previous: before.clone(),
        rx,
    });
    tx.send(TaskEvent::Finished(Err(RustError::unrecoverable_str(
        "disk on fire",
    ))))
    .unwrap();

    let effects = screen.drain();
    assert_eq!(
        screen.levels(),
        &before,
        "the rollback restores the snapshot"
    );
    assert!(screen.writes.is_empty(), "the settled write is removed");
    assert_eq!(
        effects.len(),
        1,
        "the failure throws exactly the one error: {effects:?}"
    );
    assert!(
        matches!(
            &effects[0],
            RustError::Unrecoverable { message } if message == "disk on fire"
        ),
        "the failure throws the write's error: {effects:?}"
    );
}

/// The old `append`-while-mounted: a live entry shows up in the list (and
/// in the filtered view when its level passes).
#[test]
fn append_adds_to_the_visible_list() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = LogScreen::new(env);
    screen.seed_for_capture(vec![], vec![LogLevel::Info, LogLevel::Error]);
    let entry = entry_at("2026-06-15T11:58:00Z", LogLevel::Info, "hello");
    screen.append(entry.clone());
    assert_eq!(screen.entries().len(), 1);
    assert_eq!(screen.visible().len(), 1);
    // A level outside the filter stays hidden but appended.
    let hidden = entry_at("2026-06-15T11:59:00Z", LogLevel::Debug, "world");
    screen.append(hidden);
    assert_eq!(screen.entries().len(), 2);
    assert_eq!(screen.visible().len(), 1);
}
/// A failed write must not undo a later click. If both fail, restore the
/// snapshot from before either of the two optimistic toggles.
#[test]
fn queued_level_failures_restore_the_last_saved_filter() {
    let (env, _dir, _rt) = test_env();
    let mut screen = LogScreen::new(env);
    let initial = screen.levels.clone();
    let (first, rx) = unbounded_channel();
    screen.writes.push_back(PendingWrite {
        previous: initial.clone(),
        rx,
    });
    screen.levels = vec![LogLevel::Error];
    let (second, rx) = unbounded_channel();
    screen.writes.push_back(PendingWrite {
        previous: screen.levels.clone(),
        rx,
    });
    screen.levels.clear();

    for tx in [first, second] {
        tx.send(TaskEvent::Finished(Err(RustError::unrecoverable_str(
            "save failed",
        ))))
        .unwrap();
        assert_eq!(screen.drain().len(), 1);
        if !screen.writes.is_empty() {
            assert!(screen.levels.is_empty());
        }
    }
    assert_eq!(screen.levels, initial);
}

#[test]
fn opening_logs_waits_for_the_folder_result() {
    let (env, _dir, _rt) = test_env();
    let mut screen = LogScreen::new(env);
    let (tx, rx) = unbounded_channel();
    screen.misc_rx.push(rx);
    tx.send(TaskEvent::Started).unwrap();
    assert!(screen.drain().is_empty());
    tx.send(TaskEvent::Finished(Ok(()))).unwrap();
    assert!(screen.drain().is_empty());
    assert!(screen.misc_rx.is_empty());
}

#[test]
fn a_disconnected_filter_writer_does_not_block_later_saves() {
    let (env, _dir, _rt) = test_env();
    let mut screen = LogScreen::new(env);
    let initial = screen.levels.clone();
    let (tx, rx) = unbounded_channel();
    screen.writes.push_back(PendingWrite {
        previous: initial.clone(),
        rx,
    });
    tx.send(TaskEvent::Started).unwrap();
    drop(tx);
    screen.levels.clear();

    assert_eq!(screen.drain().len(), 1);
    assert_eq!(screen.levels, initial);
    assert!(screen.writes.is_empty());
}
