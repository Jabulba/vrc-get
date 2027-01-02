/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The GPUI test platform can select or cancel a path, but cannot return
//! a platform error. Supply that outcome to each picker and deliver its
//! log entry to the window, just as the running app does.

use super::{AddPick, PickKind, PickerOutcome, ProjectsView, tests::assert_log_only};
use crate::test_support::test_env;
use alcom_core::logging::LogEntry;
use gpui::{AppContext, Entity, TestAppContext};
use std::sync::mpsc::Receiver;

fn assert_picker_error(
    view: &Entity<ProjectsView>,
    cx: &mut TestAppContext,
    errors: &Receiver<LogEntry>,
    message: &str,
) {
    assert_log_only(
        view,
        cx,
        errors.try_iter().filter(|entry| entry.message() == message),
    );
}

#[gpui::test]
async fn copy_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_copy_pick(PickerOutcome::Failed("boom".to_string()), cx)
    });
    cx.run_until_parked();
    assert_picker_error(&view, cx, &errors, "the copy-location picker failed: boom");
}

#[gpui::test]
async fn path_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_path_pick(
            PickKind::UnityHub,
            PickerOutcome::Failed("boom".to_string()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_picker_error(&view, cx, &errors, "the UnityHub picker failed: boom");
}

#[gpui::test]
async fn packages_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_packages_pick(
            crate::packages::PickKind::ImportRepositories,
            PickerOutcome::Failed("boom".to_string()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_picker_error(
        &view,
        cx,
        &errors,
        "the import-repositories picker failed: boom",
    );
}

#[gpui::test]
async fn create_picker_failure_logs_and_returns_before_the_chain(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let view = cx.new(|_| ProjectsView::new(env));
    let pick = view.update(cx, |_, _| {
        ProjectsView::create_pick_stage(PickerOutcome::Failed("boom".to_string()))
    });
    assert!(
        pick.is_none(),
        "the picker failure must return before the settings chain"
    );
    cx.run_until_parked();
    assert_picker_error(
        &view,
        cx,
        &errors,
        "the create-location picker failed: boom",
    );
}

#[gpui::test]
async fn add_picker_failure_logs_and_settles_without_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let view = cx.new(|_| ProjectsView::new(env));
    let picked = view.update(cx, |_, _| {
        ProjectsView::add_pick_stage(PickerOutcome::Failed("boom".to_string()))
    });
    assert!(matches!(picked, AddPick::Failed));
    view.update(cx, |view, cx| view.settle_add_pick(picked, None, cx));
    cx.run_until_parked();
    assert_picker_error(&view, cx, &errors, "the add-project picker failed: boom");
}
