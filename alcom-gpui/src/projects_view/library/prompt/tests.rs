// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{seeded_projects, test_env};
use gpui::{Modifiers, TestAppContext, VisualTestContext, size};

const PATH: &str = "/home/tester/Projects/MyWorld";

fn workspace(env: AppEnv) -> ProjectsView {
    let mut v = ProjectsView::new(env);
    v.setup = None;
    v.state = ProjectListState::Loaded(seeded_projects());
    v.search_query = "world".into();
    v
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[cfg(all(unix, debug_assertions))]
#[gpui::test]
async fn open_unity_recovers_when_the_editor_exits_after_a_dependency_prompt(
    cx: &mut TestAppContext,
) {
    use crate::projects::unity::UnityStatusKind;
    use crate::projects_view::library::tests::navigation::{tab_to, tree};
    use crate::projects_view::tests::{create_test_project, drive_until};
    use alcom_core::operations::projects::add_projects_from_paths;
    use std::os::unix::fs::PermissionsExt;

    cx.executor().allow_parking();
    let (env, dir, rt) = test_env();
    let project = create_test_project(dir.path(), "Retry");
    let path = project.to_str().unwrap().to_owned();
    rt.block_on(add_projects_from_paths(
        &env.settings,
        &env.io,
        vec![path.clone()],
    ))
    .unwrap();
    // Keep the editor alive without a UnityLockfile until the test releases it.
    let editor = dir.path().join("Unity");
    std::fs::write(
        &editor,
        "#!/bin/sh\ntouch \"$0.running\"\nwhile test -f \"$0\"; do sleep 0.02; done\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();

    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env);
        v.setup = None;
        v.refresh(cx);
        v
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.simulate_accessibility_activation();
    let status = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| v.unity_statuses.get(&path).map(|s| s.kind))
    };
    drive_until(cx, "initial Unity status", |cx| {
        status(cx) == Some(UnityStatusKind::Closed)
    });
    view.update(cx, |v, cx| {
        v.open_unity_dependency_dialog(
            UnityDependencyOrigin::Launch {
                project_path: path.clone(),
            },
            editor.to_str().unwrap().to_owned(),
            None,
            MissingUnityDependency::Libxml2 { solutions: vec![] },
            cx,
        );
    });
    cx.run_until_parked();
    click(cx, "continue-once");
    drive_until(cx, "editor running before the project lock", |cx| {
        editor.with_extension("running").exists() && status(cx) == Some(UnityStatusKind::Opening)
    });
    assert!(tree(cx)["nodes"].as_object().unwrap().values().any(|node| {
        node["aria"]["label"] == "Opening..." && node["aria"]["description"] == "Unavailable"
    }));

    std::fs::remove_file(editor).unwrap();
    drive_until(cx, "Open Unity available after exit", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        status(cx) == Some(UnityStatusKind::Closed)
    });
    tab_to(cx, "Open Unity");
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn missing_editor_exposes_the_required_version_and_a_failed_recheck(cx: &mut TestAppContext) {
    use crate::projects_view::library::tests::navigation::{focused, tab_to, tree};

    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = workspace(env);
        v.dialog = Some(ProjectDialog::UnityInstall(
            dialogs::UnityInstallDialogState {
                expected_version: "2022.3.62f1".into(),
                revision: None,
                rechecking: false,
                not_found: false,
            },
        ));
        v
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_eq!(focused(cx)["label"], "Unity editor missing");
    let initial = tree(cx);
    let nodes = initial["nodes"].as_object().unwrap();
    assert!(nodes.values().any(|node| {
        node["aria"]["role"] == "Label"
            && node["aria"]["value"]
                .as_str()
                .is_some_and(|s| s.contains("This project needs Unity 2022.3.62f1"))
    }));
    assert!(!nodes.values().any(|node| node["aria"]["role"] == "Alert"));

    tab_to(cx, "Check installation");
    view.update(cx, |v, cx| {
        let Some(ProjectDialog::UnityInstall(state)) = &mut v.dialog else {
            panic!()
        };
        state.not_found = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(focused(cx)["label"], "Check installation");
    assert!(tree(cx)["nodes"].as_object().unwrap().values().any(|node| {
        node["aria"]["role"] == "Alert"
            && node["aria"]["label"] == "ALCOM still can't find Unity 2022.3.62f1."
    }));
}

#[gpui::test]
async fn rosetta_prioritizes_install_then_check_and_exposes_retry(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = workspace(env.clone());
        v.open_unity_dependency_dialog(
            UnityDependencyOrigin::Launch {
                project_path: PATH.into(),
            },
            "/opt/unity/a".into(),
            Some("2022.3.62f1".into()),
            MissingUnityDependency::Rosetta,
            cx,
        );
        v
    });
    cx.simulate_resize(size(px(320.), px(568.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("install-rosetta").is_some());
    assert!(cx.debug_bounds("check-installation").is_none());
    assert!(cx.debug_bounds("continue-once").is_none());
    click(cx, "rosetta-options");
    assert!(cx.debug_bounds("check-installation").is_some());
    assert!(cx.debug_bounds("continue-once").is_some());
    assert!(cx.debug_bounds("always-continue").is_none());

    // Simulate the helper returning. macOS still owns the installation.
    view.update(cx, |v, cx| {
        let Some(ProjectDialog::UnityDependency(d)) = &mut v.dialog else {
            panic!()
        };
        d.rosetta_request_finished(true);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("install-rosetta").is_none());
    assert!(cx.debug_bounds("check-installation").is_some());
    assert!(cx.debug_bounds("continue-once").is_none());
    view.update(cx, |v, cx| {
        let Some(ProjectDialog::UnityDependency(d)) = &mut v.dialog else {
            panic!()
        };
        d.rechecked_missing(MissingUnityDependency::Rosetta);
        cx.notify();
    });
    cx.run_until_parked();
    for id in [
        "install-rosetta",
        "continue-once",
        "close-source-dialog",
        "check-installation",
    ] {
        let b = cx.debug_bounds(id).unwrap();
        assert!(
            b.left() >= px(12.) && b.right() <= px(308.) && b.bottom() <= px(568.),
            "{id} {b:?}"
        );
    }
    click(cx, "rosetta-options");
    assert!(cx.debug_bounds("install-rosetta").is_none());
    click(cx, "close-source-dialog");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
async fn rosetta_installer_failure_keeps_retry_and_manual_check_available(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = workspace(env.clone());
        v.open_migration_dependency_dialog(
            "/opt/unity/a".into(),
            None,
            MissingUnityDependency::Rosetta,
        );
        v
    });
    cx.run_until_parked();
    // The non-macOS helper always returns an error without opening an installer.
    click(cx, "install-rosetta");
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::UnityDependency(d)) = &v.dialog else {
            panic!()
        };
        assert_eq!(d.step, DependencyStep::RosettaRequestFailed);
        assert!(!d.busy());
    });
    assert!(cx.debug_bounds("install-rosetta").is_some());
    assert!(cx.debug_bounds("check-installation").is_none());
    click(cx, "rosetta-options");
    assert!(cx.debug_bounds("check-installation").is_some());
    click(cx, "continue-once");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
}

#[gpui::test]
async fn inherited_arguments_can_be_overridden_reset_or_cancelled(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = workspace(env.clone());
        v.dialog = Some(ProjectDialog::LaunchOptions(
            dialogs::LaunchOptionsDialogState::new(
                PATH.into(),
                None,
                vec!["-logFile".into(), "My Logs/Editor.log".into()],
            ),
        ));
        v
    });
    cx.simulate_resize(size(px(420.), px(754.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("launch-field-0").is_none());
    click(cx, "custom-arguments");
    cx.simulate_keystrokes("tab secondary-a");
    cx.simulate_input("New Logs/Editor.log");
    cx.simulate_keystrokes("shift-tab backspace");
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LaunchOptions(d)) = &v.dialog else {
            panic!()
        };
        assert_eq!(d.dialog.args, ["-logFil", "New Logs/Editor.log"]);
        assert_eq!(v.search_query, "world");
    });
    click(cx, "option-Remove-1");
    assert!(cx.debug_bounds("launch-field-1").is_none());
    click(cx, "reset-options");
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LaunchOptions(d)) = &v.dialog else {
            panic!()
        };
        assert_eq!(d.dialog.args, d.dialog.default_args);
    });
    click(cx, "custom-arguments");
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LaunchOptions(d)) = &v.dialog else {
            panic!()
        };
        assert_eq!(d.dialog.current_value(), None);
        assert!(v.launch_options_fhs.is_empty());
    });
    click(cx, "custom-arguments");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| {
        assert!(v.dialog.is_none());
        assert!(v.launch_options_fhs.is_empty());
    });
}

#[gpui::test]
async fn narrow_removal_keeps_cancel_visible_and_trash_is_opt_in(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = workspace(env.clone());
        v.open_remove_dialog(PATH.into(), false, cx);
        v
    });
    #[cfg(debug_assertions)]
    cx.simulate_accessibility_activation();
    for width in [420., 320.] {
        cx.simulate_resize(size(px(width), px(568.)));
        cx.run_until_parked();
        for id in ["close-source-dialog", "confirm-removal"] {
            let b = cx.debug_bounds(id).unwrap();
            assert!(b.left() >= px(12.) && b.right() <= px(width - 12.) && b.bottom() <= px(568.));
        }
    }
    #[cfg(debug_assertions)]
    {
        let dialog = crate::projects_view::library::tests::navigation::tree(cx);
        let nodes = dialog["nodes"].as_object().unwrap();
        for value in [
            "My Cool World · /home/tester/Projects/MyWorld",
            "The project files will stay on disk.",
        ] {
            assert!(
                nodes.values().any(|n| n["aria"]["value"] == value),
                "{value}"
            );
        }
    }
    click(cx, "trash-folder");
    #[cfg(debug_assertions)]
    {
        let dialog = crate::projects_view::library::tests::navigation::tree(cx);
        assert!(dialog["nodes"].as_object().unwrap().values().any(|n| {
            n["aria"]["role"] == "Alert"
                && n["aria"]["label"]
                    .as_str()
                    .is_some_and(|s| s.contains("all its files to the trash"))
        }));
    }
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.dialog,Some(ProjectDialog::Remove(d)) if d.trash))
    });
    click(cx, "close-source-dialog");
    view.update(cx, |v, cx| v.open_remove_dialog(PATH.into(), false, cx));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.dialog,Some(ProjectDialog::Remove(d)) if !d.trash))
    });
    cx.simulate_keystrokes("escape");
    view.update(cx, |v, cx| {
        v.open_remove_dialog("/missing".into(), false, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("trash-folder").is_none());
}

#[gpui::test]
async fn editing_a_name_does_not_change_the_library_search(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = workspace(env.clone());
        v.open_rename_dialog(PATH.into(), cx);
        v
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Evening 🌅");
    cx.simulate_keystrokes("backspace");
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.dialog,Some(ProjectDialog::Rename(d)) if d.name == "Evening "));
        assert_eq!(v.search_query, "world");
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
}
#[gpui::test]
async fn long_argument_lists_reveal_the_keyboard_focus(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = workspace(env.clone());
        v.dialog = Some(ProjectDialog::LaunchOptions(
            dialogs::LaunchOptionsDialogState::new(
                PATH.into(),
                Some((0..10).map(|i| format!("arg{i}")).collect()),
                Vec::new(),
            ),
        ));
        v
    });
    cx.simulate_resize(size(px(420.), px(754.)));
    cx.run_until_parked();
    click(cx, "launch-field-0");
    for _ in 1..10 {
        cx.simulate_keystrokes("tab");
    }
    let last = cx.debug_bounds("launch-field-9").unwrap();
    let add = cx.debug_bounds("add-option").unwrap();
    assert!(last.bottom() < add.top() && last.top() > px(0.));
    click(cx, "add-option");
    cx.simulate_input("new argument");
    cx.run_until_parked();
    let last = cx.debug_bounds("launch-field-10").unwrap();
    assert!(last.bottom() < cx.debug_bounds("add-option").unwrap().top());
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LaunchOptions(d)) = &v.dialog else {
            panic!()
        };
        assert_eq!(d.dialog.args[10], "new argument");
    });
}

#[gpui::test]
async fn project_action_menu_supports_keyboard_selection_and_escape(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = workspace(env.clone());
        v.open_project_menu(PATH.into(), Some(gpui::point(px(300.), px(300.))), cx);
        v
    });
    cx.simulate_resize(size(px(980.), px(740.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.open_menu.is_none());
        assert!(
            matches!(&v.dialog,Some(ProjectDialog::Remove(d)) if !d.trash && d.project_path == PATH)
        );
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn launch_dialog_tabs_through_fields_actions_and_row_tools_only(cx: &mut TestAppContext) {
    use crate::projects_view::library::tests::navigation::{focused, press};
    cx.executor().allow_parking();
    let (env, _dir, _rt) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = workspace(env);
        v.dialog = Some(ProjectDialog::LaunchOptions(
            dialogs::LaunchOptionsDialogState::new(
                PATH.into(),
                Some(vec!["one".into(), "two".into()]),
                Vec::new(),
            ),
        ));
        v
    });
    cx.simulate_resize(size(px(460.), px(580.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let mut labels = vec![];
    for _ in 0..20 {
        cx.simulate_keystrokes("tab");
        cx.update(|w, app| {
            let v = view.read(app);
            assert!(
                v.library
                    .prompt_focus
                    .as_ref()
                    .unwrap()
                    .contains_focused(w, app)
            );
        });
        let label = focused(cx)["label"].as_str().unwrap().to_owned();
        if labels.contains(&label) {
            break;
        }
        labels.push(label);
    }
    assert!(
        labels
            .windows(2)
            .any(|pair| pair == ["Argument 1", "Argument 2"]),
        "{labels:?}"
    );
    for expected in [
        "Add argument",
        "Remove row 1",
        "Remove row 2",
        "Cancel",
        "Save",
    ] {
        assert!(
            labels.iter().any(|s| s == expected),
            "{expected} missing in {labels:?}"
        );
    }
    assert!(
        !labels
            .iter()
            .any(|s| s == "Move up row 1" || s == "Move down row 2")
    );
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(cx)["label"], labels.last().unwrap().as_str());
    cx.simulate_keystrokes("tab");
    press(cx, "enter");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
}
