// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::app::AppEnv;
use crate::projects_view::tests::{drive_until, seeded_projects, test_env};
use crate::updater::{AvailableUpdate, DownloadProgressState, estimated_total_size};
use alcom_core::logging::LogEntry;
use alcom_core::updater::UpdaterStatus;
use alcom_core::updater::testharness::{
    MockResponse, MockUpdateServer, expected_test_status, host_platform_key, platform,
    release_manifest, test_executable_path,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use std::sync::mpsc::Receiver;

fn open<'a>(
    cx: &'a mut TestAppContext,
    env: &AppEnv,
    dir: &Path,
    server: &MockUpdateServer,
) -> (Entity<ProjectsView>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.app_version = "2.3.0".into();
        v.updater_service = Arc::new(
            UpdaterService::new(
                env.http.clone(),
                env.config.clone(),
                v.app_version.parse().unwrap(),
                Some(test_executable_path(dir)),
            )
            .with_test_endpoint(server.url("/").parse().unwrap()),
        );
        v
    });
    cx.simulate_resize(size(px(1200.), px(860.)));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let position = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    cx.simulate_click(position, Modifiers::default());
    cx.run_until_parked();
}

// The real window receives errors from both the worker and the dialog.
// Replay the records through its log handler before checking for duplicate toasts.
fn assert_logged_without_toast(
    view: &Entity<ProjectsView>,
    cx: &mut TestAppContext,
    errors: &Receiver<LogEntry>,
) {
    let entries = errors
        .try_iter()
        .filter(|entry| {
            entry
                .target()
                .split("::")
                .any(|part| matches!(part, "updater" | "updates"))
        })
        .collect::<Vec<_>>();
    assert!(
        !entries.is_empty(),
        "the failure needs a diagnostic in Logs"
    );
    view.update(cx, |v, cx| {
        for entry in entries {
            v.log_entry_event(entry, cx);
        }
        assert!(
            v.toasts.is_empty(),
            "unexpected updater toast: {:?}",
            v.toasts.iter().map(|t| &t.title).collect::<Vec<_>>()
        );
    });
}

pub(in crate::projects_view::library) fn offer(status: UpdaterStatus) -> UpdateFlow {
    UpdateFlow::open(AvailableUpdate {
        current_version: "2.3.0".into(),
        latest_version: "2.4.0".into(),
        status,
        release_notes: Some("- 更新情報 · https://example.org/notes".into()),
        updater_disabled_messages: None,
        slot_version: 1,
    })
}

fn serve_release(server: &MockUpdateServer, version: &str) {
    // Deliberately invalid signature. No fixture here can reach a system installer.
    let manifest = release_manifest(
        version,
        Some("Release notes"),
        &host_platform_key(),
        platform(&server.url("/payload"), "invalid!", &[]),
    );
    server.set_route("/", MockResponse::Body(manifest.into_bytes()));
}

#[gpui::test]
async fn later_keeps_the_mobile_reminder_until_a_successful_recheck(cx: &mut TestAppContext) {
    let (env, dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let server = MockUpdateServer::start();
    let (view, cx) = open(cx, &env, dir.path(), &server);
    cx.simulate_resize(size(px(320.), px(675.)));
    view.update(cx, |v, cx| {
        v.seed_update_dialog_for_capture(offer(UpdaterStatus::Updatable));
        cx.notify();
    });
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    let modal = cx.debug_bounds("update-dialog").unwrap();
    for id in ["update-later", "update-install", "update-changelog"] {
        let bounds = cx.debug_bounds(id).unwrap();
        assert!(modal.contains(&bounds.origin) && modal.contains(&bounds.bottom_right()));
    }
    cx.simulate_resize(size(px(920.), px(400.)));
    cx.run_until_parked();
    let notice = cx.debug_bounds("update-notice").unwrap();
    let install = cx.debug_bounds("update-install").unwrap();
    assert!(notice.origin.y > px(0.) && notice.bottom() <= install.origin.y);
    assert!(install.bottom() <= px(400.));
    cx.simulate_resize(size(px(320.), px(675.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-dialog").is_none());
    assert!(server.requests().is_empty());
    server.set_route("/", MockResponse::Status(500));
    click(cx, "open-sidebar");
    click(cx, "update-reminder");
    drive_until(cx, "failed check", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.update_dialog, Some(UpdateFlow::CheckFailed))
        })
    });
    view.read_with(cx, |v, _| {
        assert_eq!(v.available_update.as_deref(), Some("2.4.0"));
        assert!(v.library.menu.is_none());
    });
    assert_logged_without_toast(&view, cx, &errors);
    server.set_route("/", MockResponse::Status(204));
    click(cx, "update-retry");
    drive_until(cx, "current version", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.update_dialog, Some(UpdateFlow::UpToDate))
        })
    });
    click(cx, "update-done");
    click(cx, "open-sidebar");
    assert!(cx.debug_bounds("update-reminder").is_none());
}

#[gpui::test]
async fn cancelling_a_check_discards_its_response_and_keeps_the_reminder(cx: &mut TestAppContext) {
    let (env, dir, _rt) = test_env();
    let server = MockUpdateServer::start();
    serve_release(&server, "2.5.0");
    let (view, cx) = open(cx, &env, dir.path(), &server);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.available_update = Some("2.4.0".into());
            v.check_for_update(cx);
            assert_eq!(v.update_dialog, Some(UpdateFlow::Checking));
            v.close_update(window, cx);
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.update_dialog.is_none());
        assert_eq!(v.available_update.as_deref(), Some("2.4.0"));
    });
    click(cx, "update-reminder");
    drive_until(cx, "new confirmation", |cx| {
        view.read_with(cx, |v, _| {
            matches!(&v.update_dialog, Some(UpdateFlow::Confirming(u)) if u.latest_version == "2.5.0")
        })
    });
    cx.simulate_click(gpui::point(px(10.), px(10.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-dialog").is_none());
}

#[gpui::test]
async fn settings_checks_use_the_selected_channel_and_reset_the_reminder(cx: &mut TestAppContext) {
    let (env, dir, _rt) = test_env();
    let server = MockUpdateServer::start();
    serve_release(&server, "2.4.0-beta.1");
    let (view, cx) = open(cx, &env, dir.path(), &server);
    view.update(cx, |v, cx| {
        let mut global = v.settings_global_info();
        global.check_for_updates = true;
        let mut screen = SettingsScreen::new(env.clone(), global);
        screen.load();
        v.settings = Some(screen);
        cx.notify();
    });
    drive_until(cx, "settings loaded", |cx| {
        view.read_with(cx, |v, _| {
            v.settings.as_ref().unwrap().load.data().is_some()
        })
    });
    click(cx, "settings-About");
    click(cx, "beta-updates");
    click(cx, "check-alcom");
    drive_until(cx, "beta offer", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.update_dialog, Some(UpdateFlow::Confirming(_)))
        })
    });
    view.read_with(cx, |v, _| {
        assert!(v.updates.beta);
        assert_eq!(v.available_update.as_deref(), Some("2.4.0-beta.1"));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-reminder").is_some());
    click(cx, "beta-updates");
    assert!(cx.debug_bounds("update-reminder").is_none());
}

#[gpui::test]
async fn expired_offer_requires_a_fresh_check_without_downloading(cx: &mut TestAppContext) {
    let (env, dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let server = MockUpdateServer::start();
    serve_release(&server, "2.5.0");
    let (view, cx) = open(cx, &env, dir.path(), &server);
    // Simulate a dialog that outlived the check that populated its install slot.
    view.update(cx, |v, cx| {
        v.seed_update_dialog_for_capture(offer(UpdaterStatus::Updatable));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "update-install");
    drive_until(cx, "expired offer", |cx| {
        view.read_with(cx, |v, _| {
            matches!(
                v.update_dialog,
                Some(UpdateFlow::InstallFailed {
                    problem: InstallProblem::Expired,
                    ..
                })
            )
        })
    });
    assert!(server.requests().is_empty());
    assert!(cx.debug_bounds("update-install").is_none());
    assert_logged_without_toast(&view, cx, &errors);
    click(cx, "update-retry");
    drive_until(cx, "fresh confirmation", |cx| {
        view.read_with(cx, |v, _| {
            matches!(&v.update_dialog, Some(UpdateFlow::Confirming(u)) if u.latest_version == "2.5.0")
        })
    });
    assert!(server.requests().iter().all(|r| r.path() != "/payload"));
}

#[gpui::test]
async fn retry_requires_a_new_confirmation_if_the_release_changed(cx: &mut TestAppContext) {
    if expected_test_status() != UpdaterStatus::Updatable {
        return;
    }
    let (env, dir, runtime) = test_env();
    let errors = runtime.capture_errors();
    let server = MockUpdateServer::start();
    serve_release(&server, "2.4.0");
    server.set_route("/payload", MockResponse::Status(503));
    let (view, cx) = open(cx, &env, dir.path(), &server);
    view.update(cx, |v, cx| v.check_for_update(cx));
    drive_until(cx, "update offer", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.update_dialog, Some(UpdateFlow::Confirming(_)))
        })
    });
    for (i, id) in ["update-install", "update-retry"].into_iter().enumerate() {
        click(cx, id);
        drive_until(cx, "download error", |cx| {
            view.read_with(cx, |v, _| {
                matches!(
                    v.update_dialog,
                    Some(UpdateFlow::InstallFailed {
                        problem: InstallProblem::Interrupted,
                        ..
                    })
                )
            })
        });
        assert_logged_without_toast(&view, cx, &errors);
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|r| r.path() == "/payload")
                .count(),
            i + 1
        );
    }
    serve_release(&server, "2.5.0");
    click(cx, "update-retry");
    drive_until(cx, "changed offer", |cx| {
        view.read_with(cx, |v, _| {
            matches!(&v.update_dialog, Some(UpdateFlow::Confirming(u)) if u.latest_version == "2.5.0")
        })
    });
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path() == "/payload")
            .count(),
        2
    );
    server.set_route("/payload", MockResponse::Body(b"unsigned".to_vec()));
    click(cx, "update-install");
    drive_until(cx, "signature failure", |cx| {
        view.read_with(cx, |v, _| {
            matches!(
                v.update_dialog,
                Some(UpdateFlow::InstallFailed {
                    problem: InstallProblem::Verification,
                    ..
                })
            )
        })
    });
    assert!(env.config.get().gpui.pending_update_version.is_none());
    assert_logged_without_toast(&view, cx, &errors);
    assert!(cx.debug_bounds("update-install").is_none());
    click(cx, "update-close");
    assert!(cx.debug_bounds("update-reminder").is_some());
}

#[gpui::test]
async fn manual_offers_and_locked_stages_have_only_applicable_controls(cx: &mut TestAppContext) {
    let (env, dir, _rt) = test_env();
    let server = MockUpdateServer::start();
    let (view, cx) = open(cx, &env, dir.path(), &server);
    let seed = |cx: &mut VisualTestContext, flow| {
        view.update(cx, |v, cx| {
            v.seed_update_dialog_for_capture(flow);
            cx.notify();
        });
        cx.run_until_parked();
    };
    for status in [
        UpdaterStatus::NoPlatform,
        UpdaterStatus::NotUpdatable,
        UpdaterStatus::UpdaterDisabled,
    ] {
        let flow = offer(status);
        assert!(flow.clone().start_download().is_none());
        seed(cx, flow);
        assert!(cx.debug_bounds("update-install").is_none());
        assert_eq!(
            cx.debug_bounds("update-download-page").is_some(),
            status != UpdaterStatus::UpdaterDisabled
        );
        click(cx, "update-close");
    }
    let mut flow = offer(UpdaterStatus::Updatable).start_download().unwrap();
    for stage in [
        "Downloading update",
        "Installing update",
        "Relaunching ALCOM",
    ] {
        assert_eq!(title(&flow, Language::En), stage);
        seed(cx, flow.clone());
        assert!(cx.debug_bounds("update-dismiss").is_none());
        cx.simulate_keystrokes("escape");
        cx.simulate_click(gpui::point(px(10.), px(10.)), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("update-dialog").is_some());
        if flow.progress().is_some() {
            flow.mark_downloaded();
        } else {
            flow.mark_installed();
        }
    }
    assert!(server.requests().is_empty());
}

#[gpui::test]
async fn disabled_update_actions_cannot_open_a_check_or_start_a_download(cx: &mut TestAppContext) {
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env);
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v
    });
    view.update(cx, |v, cx| {
        v.check_for_update(cx);
        assert!(v.update_dialog.is_none());
        // A queued action must still be refused even if an offer was visible.
        v.seed_update_dialog_for_capture(offer(UpdaterStatus::Updatable));
        v.start_update_install(cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-dialog").is_none());
    assert!(cx.debug_bounds("update-reminder").is_none());
}

#[gpui::test]
async fn startup_leaves_the_shared_update_marker_and_channel_untouched(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let version = env!("CARGO_PKG_VERSION");
    rt.block_on(async {
        let mut config = env.config.load_mut().await.unwrap();
        config.gpui.pending_update_version = Some(version.into());
        config.release_channel = "beta".into();
        config.save().await.unwrap();
    });
    let (_view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.confirm_installed_update(cx);
        v
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-dialog").is_none());
    assert!(cx.debug_bounds("update-reminder").is_none());
    assert_eq!(
        env.config.get().gpui.pending_update_version.as_deref(),
        Some(version)
    );
    assert_eq!(env.config.get().release_channel, "beta");
}

#[gpui::test]
async fn completion_is_shown_once_and_only_for_the_installed_version(cx: &mut TestAppContext) {
    let (env, dir, rt) = test_env();
    let server = MockUpdateServer::start();
    let (view, cx) = open(cx, &env, dir.path(), &server);
    for (target, complete) in [("2.4.0", false), ("2.3.0", true)] {
        rt.block_on(async {
            let mut config = env.config.load_mut().await.unwrap();
            config.gpui.pending_update_version = Some(target.into());
            config.save().await.unwrap();
        });
        view.update(cx, |v, cx| v.confirm_installed_update(cx));
        drive_until(cx, "consume pending version", |_| {
            env.config.get().gpui.pending_update_version.is_none()
        });
        assert_eq!(cx.debug_bounds("update-done").is_some(), complete);
        if complete {
            click(cx, "update-done");
        }
        view.update(cx, |v, cx| v.confirm_installed_update(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("update-dialog").is_none());
    }
    assert!(server.requests().is_empty());
}

#[test]
fn transfers_report_real_bytes_without_inventing_a_percentage() {
    let initial = DownloadProgressState::initial();
    let bytes = estimated_total_size() as usize + 5_000_000;
    let unknown = initial
        .apply_progress(bytes, None)
        .apply_progress(2_000_000, Some(0));
    assert_eq!(
        content::transfer(unknown, Language::En),
        (
            format!("{:.1} MB received", (bytes + 2_000_000) as f64 / 1e6),
            None
        )
    );
    let known = initial.apply_progress(29_000_000, Some(100_000_000));
    assert!(content::transfer(known, Language::De).0.contains("29,0"));
    assert!(content::transfer(unknown, Language::Fr).0.contains(','));
    assert_eq!(
        content::transfer(known, Language::En),
        ("29.0 of 100.0 MB · 29%".into(), Some(0.29))
    );
}
