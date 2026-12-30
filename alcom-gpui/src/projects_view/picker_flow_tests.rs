/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The five picker flows' failure-surface tests (ticket #042): injecting a
//! platform picker failure into each flow's outcome handling must log the
//! failure and raise no toast — #042's unified policy (old-UI evidence:
//! picker.rs's module doc).
//!
//! gpui 0.3.0's test platform answers a path prompt only with a selection
//! (`simulate_path_prompt_response` always sends `Ok`), so a platform
//! failure cannot be injected through the real prompt path; these tests
//! inject [`PickerOutcome::Failed`] at each flow's handling seam — the
//! parse stage's mapping onto `Failed` is pinned by picker.rs's own unit
//! tests.

use super::{AddPick, PickKind, PickerOutcome, ProjectsView, ToastKind};
use crate::test_support::test_env;
use gpui::{AppContext, Entity, TestAppContext};
use std::sync::{LazyLock, Mutex};

/// The log records captured during the tests (ticket #042's log-axis
/// assertion); every flow's failure message is unique, so parallel tests
/// cannot interfere with each other's assertions.
static CAPTURED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Error
    }

    fn log(&self, record: &log::Record) {
        CAPTURED.lock().unwrap().push(record.args().to_string());
    }

    fn flush(&self) {}
}

/// Installs the capturing logger (once per process — a logger installed
/// elsewhere wins, but no other test in this crate installs one). The
/// buffer is never cleared: every flow's message is unique, so a test
/// only ever matches its own line.
fn begin_capture() {
    let _ = log::set_boxed_logger(Box::new(CapturingLogger));
    log::set_max_level(log::LevelFilter::Error);
}

/// Asserts the flow logged its picker-failure line verbatim.
fn assert_logged(message: &str) {
    let lines = CAPTURED.lock().unwrap();
    assert!(
        lines.iter().any(|line| line == message),
        "the picker failure must log {message:?}; captured: {lines:?}"
    );
}

/// Asserts the view carries no error toast.
fn assert_no_error_toast(view: &Entity<ProjectsView>, cx: &mut TestAppContext) {
    view.read_with(cx, |view, _| {
        let titles = view
            .toasts
            .iter()
            .filter(|toast| toast.kind == ToastKind::Error)
            .map(|toast| toast.title.to_string())
            .collect::<Vec<_>>();
        assert!(
            titles.is_empty(),
            "the picker failure must raise no toast: {titles:?}"
        );
    });
}

/// The copy flow: a picker failure logs and toasts nothing — the old
/// `utilPickDirectory` folded a dialog failure into its `NoFolderSelected`
/// no-op, and its only picker-stage error was unrecoverable (toast
/// skipped, logged).
#[gpui::test]
async fn copy_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    begin_capture();
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_copy_pick(PickerOutcome::Failed("boom".to_string()), cx)
    });
    cx.run_until_parked();
    assert_no_error_toast(&view, cx);
    assert_logged("the copy-location picker failed: boom");
}

/// The settings/setup pickers: the same unified surface — logged, no
/// toast.
#[gpui::test]
async fn path_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    begin_capture();
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_path_pick(
            PickKind::UnityHub,
            PickerOutcome::Failed("boom".to_string()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_no_error_toast(&view, cx);
    assert_logged("the UnityHub picker failed: boom");
}

/// The packages pickers (the open- and save-dialog branches share the
/// seam): logged, no toast.
#[gpui::test]
async fn packages_picker_failure_logs_without_raising_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    begin_capture();
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env));
    view.update(cx, |view, cx| {
        view.handle_packages_pick(
            crate::packages::PickKind::ImportRepositories,
            PickerOutcome::Failed("boom".to_string()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_no_error_toast(&view, cx);
    assert_logged("the import-repositories picker failed: boom");
}

/// The create flow: a picker failure logs and the pick stage yields
/// `None`, so the flow returns before the settings chain — the only stage
/// that could raise a toast.
#[gpui::test]
async fn create_picker_failure_logs_and_returns_before_the_chain(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    begin_capture();
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env));
    let pick = view.update(cx, |_, _| {
        ProjectsView::create_pick_stage(PickerOutcome::Failed("boom".to_string()))
    });
    assert!(
        pick.is_none(),
        "the picker failure must return before the settings chain"
    );
    cx.run_until_parked();
    assert_no_error_toast(&view, cx);
    assert_logged("the create-location picker failed: boom");
}

/// The add flow: a picker failure logs at the pick stage, and the settle
/// (the old mutation's outcome switch) raises no toast for it.
#[gpui::test]
async fn add_picker_failure_logs_and_settles_without_a_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    begin_capture();
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env));
    let picked = view.update(cx, |_, _| {
        ProjectsView::add_pick_stage(PickerOutcome::Failed("boom".to_string()))
    });
    assert!(matches!(picked, AddPick::Failed));
    view.update(cx, |view, cx| view.settle_add_pick(picked, None, cx));
    cx.run_until_parked();
    assert_no_error_toast(&view, cx);
    assert_logged("the add-project picker failed: boom");
}
