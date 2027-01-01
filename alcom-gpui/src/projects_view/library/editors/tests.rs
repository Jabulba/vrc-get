// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{drive_until, seeded_projects, test_env};
use alcom_core::config::UnityHubAccessMethod;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};

fn open<'a>(
    env: &AppEnv,
    cx: &'a mut TestAppContext,
) -> (Entity<ProjectsView>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.watch_editor_installations(cx);
        v
    });
    cx.simulate_resize(size(px(1120.), px(780.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("editor-reminder").is_none());
    env.unity_hub_update.notify_installations_changed();
    drive_until(cx, "empty editor list", |cx| {
        view.read_with(cx, |v, _| v.library.editor_missing)
    });
    (view, cx)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn wait_for(view: &Entity<ProjectsView>, cx: &mut VisualTestContext, check: Check) {
    drive_until(cx, "editor dialog state", |cx| {
        view.read_with(cx, |v, _| {
            v.library
                .editor_dialog
                .as_ref()
                .is_some_and(|d| d.check == check)
        })
    });
}

#[gpui::test]
async fn rail_and_drawer_coexist_with_updates_and_offer_settings(cx: &mut TestAppContext) {
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = open(&env, cx);
    view.update(cx, |v, cx| {
        v.library.prefs.collapsed = true;
        v.available_update = Some("2.4.0".into());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-reminder").is_some());
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("check-editors").is_none());
    cx.simulate_resize(size(px(320.), px(568.)));
    cx.run_until_parked();
    click(cx, "open-sidebar");
    assert!(cx.debug_bounds("update-reminder").is_some());
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    // Keep the largest dialog test independent of a locally installed Hub.
    view.update(cx, |v, cx| {
        v.library.editor_dialog.as_mut().unwrap().hub = Some(false);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("download-hub").is_some());
    view.read_with(cx, |v, _| {
        assert!(v.library.menu.is_none());
        assert_eq!(v.available_update.as_deref(), Some("2.4.0"));
    });
    let check = cx.debug_bounds("check-editors").unwrap();
    assert!(check.bottom() <= px(568.));
    for id in [
        "close-source-dialog",
        "check-editors",
        "open-unity-hub",
        "editor-settings",
    ] {
        let bounds = cx.debug_bounds(id).unwrap();
        assert!(bounds.left() >= px(0.) && bounds.right() <= px(320.));
        assert!(bounds.top() >= px(0.) && bounds.bottom() <= check.bottom());
    }
    assert!(cx.debug_bounds("editor-settings").unwrap().bottom() < check.top());
    let dialog = view.read_with(cx, |v, _| {
        v.library.editor_dialog.as_ref().unwrap().focus.clone()
    });
    for _ in 0..4 {
        let before = cx.update(|w, cx| w.focused(cx).unwrap());
        cx.simulate_keystrokes("tab");
        cx.update(|w, cx| {
            assert!(dialog.contains_focused(w, cx));
            assert!(!before.is_focused(w));
        });
    }
    click(cx, "editor-settings");
    drive_until(cx, "Unity settings", |cx| {
        view.read_with(cx, |v, _| {
            v.settings.as_ref().is_some_and(|s| s.load.data().is_some())
        })
    });
    assert!(cx.debug_bounds("add-editor").is_some());
    assert!(cx.debug_bounds("check-editors").is_none());
}

#[gpui::test]
async fn failed_discovery_leaves_the_reminder_and_allows_retry(cx: &mut TestAppContext) {
    let (env, dir, runtime) = test_env();
    runtime.block_on(async {
        let mut config = env.config.load_mut().await.unwrap();
        config.unity_hub_access_method = UnityHubAccessMethod::CallCli;
        config.gpui.unity_cli_path = Some(dir.path().join("missing").to_str().unwrap().to_owned());
        config.save().await.unwrap();
    });
    let (view, cx) = open(&env, cx);
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    click(cx, "check-editors");
    wait_for(&view, cx, Check::Failed);
    click(cx, "close-source-dialog");
    assert!(cx.debug_bounds("editor-reminder").is_some());
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
}

#[cfg(unix)]
fn configure_hub(env: &AppEnv, runtime: &tokio::runtime::Runtime, hub: &std::path::Path) {
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_unity_hub_path(hub.to_str().unwrap());
        settings.save().await.unwrap();
        let mut config = env.config.load_mut().await.unwrap();
        config.unity_hub_access_method = UnityHubAccessMethod::CallHub;
        config.save().await.unwrap();
    });
}

#[cfg(unix)]
#[gpui::test]
async fn retry_accepts_any_editor_and_closes_the_dialog_once(cx: &mut TestAppContext) {
    use crate::projects_view::tests::fake_unity_hub;
    let (env, dir, runtime) = test_env();
    let gate = dir.path().join("ready");
    std::fs::write(&gate, "").unwrap();
    let hub = fake_unity_hub(dir.path(), "hub", &gate, "");
    configure_hub(&env, &runtime, &hub);
    let (view, cx) = open(&env, cx);
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    assert!(cx.debug_bounds("download-hub").is_none());
    click(cx, "check-editors");
    wait_for(&view, cx, Check::StillMissing);
    fake_unity_hub(
        dir.path(),
        "hub",
        &gate,
        "2022.3.62f1 (x86_64) installed at /opt/unity/2022.3.62f1",
    );
    click(cx, "check-editors");
    drive_until(cx, "an older editor also clears the reminder", |cx| {
        view.read_with(cx, |v, _| !v.library.editor_missing)
    });
    view.read_with(cx, |v, _| {
        assert!(v.library.editor_dialog.is_none());
        assert_eq!(v.toasts.len(), 1);
    });
    assert!(cx.debug_bounds("editor-reminder").is_none());
}

#[cfg(unix)]
#[gpui::test]
async fn manual_editor_changes_update_the_sidebar(cx: &mut TestAppContext) {
    use crate::projects_view::tests::fake_unity_hub;
    let (env, dir, _runtime) = test_env();
    let (view, cx) = open(&env, cx);
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    click(cx, "editor-settings");
    drive_until(cx, "editor picker", |cx| {
        view.read_with(cx, |v, _| {
            v.settings.as_ref().is_some_and(|s| s.load.data().is_some())
        })
    });
    click(cx, "add-editor");
    let gate = dir.path().join("ready");
    std::fs::write(&gate, "").unwrap();
    let editor = fake_unity_hub(dir.path(), "Unity", &gate, "2022.3.62f1");
    cx.simulate_path_prompt_response(|_| Some(vec![editor.clone()]));
    drive_until(cx, "manually added editor", |cx| {
        view.read_with(cx, |v, _| !v.library.editor_missing)
    });
    assert!(cx.debug_bounds("editor-reminder").is_none());
    click(cx, "remove-editor-0");
    click(cx, "confirm-setting");
    drive_until(cx, "last editor removed", |cx| {
        view.read_with(cx, |v, _| v.library.editor_missing)
    });
    assert!(editor.exists());
    assert!(cx.debug_bounds("editor-reminder").is_some());
}

#[cfg(unix)]
#[gpui::test]
async fn closing_while_checking_does_not_cancel_discovery_or_reopen_the_dialog(
    cx: &mut TestAppContext,
) {
    use crate::projects_view::tests::fake_unity_hub;
    let (env, dir, runtime) = test_env();
    let gate = dir.path().join("ready");
    let hub = fake_unity_hub(
        dir.path(),
        "hub",
        &gate,
        "2022.3.62f1 (x86_64) installed at /opt/unity/2022.3.62f1",
    );
    configure_hub(&env, &runtime, &hub);
    let (view, cx) = open(&env, cx);
    click(cx, "editor-reminder");
    wait_for(&view, cx, Check::Ready);
    assert!(!runtime.block_on(env.unity_hub_update.is_loading_from_unity_hub_in_progress()));
    click(cx, "check-editors");
    wait_for(&view, cx, Check::Checking);
    click(cx, "check-editors");
    click(cx, "close-source-dialog");
    std::fs::write(&gate, "").unwrap();
    drive_until(cx, "background check", |cx| {
        view.read_with(cx, |v, _| !v.library.editor_missing)
    });
    view.read_with(cx, |v, _| {
        assert!(v.library.editor_dialog.is_none());
        assert!(v.toasts.is_empty());
    });
}
