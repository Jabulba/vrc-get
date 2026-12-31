// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{create_test_project, drive_until, seeded_projects, test_env};
use gpui::{Modifiers, TestAppContext, point, size};
use std::fs;

const ID: &str = "dev.example.studio";

fn folder(root: &Path, name: &str, version: &str) -> PathBuf {
    let path = root.join(name);
    fs::create_dir(&path).unwrap();
    let json = serde_json::json!({"name":ID,"displayName":"Studio","version":version,"url":""});
    fs::write(path.join("package.json"), json.to_string()).unwrap();
    fs::write(path.join("source.txt"), name).unwrap();
    path
}

/// Use the real folder reader, resolver and installer in a temporary VPM home.
/// Two folders with the same ID and version must remain distinct when installing.
#[gpui::test]
async fn review_register_install_and_unlist_a_selected_folder(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let project = create_test_project(dir.path(), "Sample");
    let manifest = project.join("Packages/vpm-manifest.json");
    let before = fs::read(&manifest).unwrap();
    let one = folder(dir.path(), "one", "1.0.0");
    let two = folder(dir.path(), "two", "1.0.0");
    let skipped = folder(dir.path(), "skip", "1.1.0");
    let broken = dir.path().join("broken");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join("package.json"), "not json").unwrap();
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_official_repository(true);
        settings.set_ignore_curated_repository(true);
        settings.require_save();
        settings.save().await.unwrap();
    });
    let mut seed = serde_json::to_value(seeded_projects()).unwrap();
    seed["projects"].as_array_mut().unwrap().truncate(1);
    seed["projects"][0]["path"] = serde_json::json!(&project);
    seed["projects"][0]["display_name"] = serde_json::json!("Example avatar");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(serde_json::from_value(seed).unwrap());
        v.open_resource(PackagesTab::UserPackages, cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    let settle = |cx: &mut TestAppContext| {
        drive_until(cx, "local packages and usage", |cx| {
            view.read_with(cx, |v, _| {
                let s = v.packages.as_ref().unwrap();
                s.local.native
                    && !s.local_busy()
                    && !s.local.checking()
                    && !s.local.choosing()
                    && !s.local.saving_visibility()
            })
        });
    };
    settle(cx);
    cx.simulate_click(point(px(836.), px(330.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && options.multiple && !options.files);
        Some(vec![
            one.clone(),
            two.clone(),
            skipped,
            one.clone(),
            dir.path().to_owned(),
            broken,
        ])
    });
    settle(cx);
    view.update(cx, |v, cx| {
        let s = v.packages.as_mut().unwrap();
        let choices = s.local.review.as_mut().unwrap();
        assert_eq!(
            choices.iter().map(|c| c.selected).collect::<Vec<_>>(),
            [true, true, true, false, false, false]
        );
        assert_eq!(
            choices[3].package.as_ref().unwrap_err(),
            &"packages.already_added"
        );
        assert_eq!(
            choices[4].package.as_ref().unwrap_err(),
            &"local.missing_package_json"
        );
        choices[2].selected = false;
        assert!(s.user_packages_load_state().data().unwrap().is_empty());
        s.register_folders();
        cx.notify();
    });
    settle(cx);
    let path = two.to_str().unwrap();
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert_eq!(s.local.expanded.as_deref(), one.to_str());
        let rows = s.local_results(&eligible_projects(&v.state));
        assert_eq!(rows.counts, [2, 0, 2]);
        assert!(rows.rows.iter().all(|r| r.available.len() == 1));
    });
    let wait_for_review = |cx: &mut TestAppContext| {
        drive_until(cx, "change review", |cx| {
            view.read_with(cx, |v, _| {
                let m = v.manage.as_ref().unwrap();
                assert_eq!(m.search, ID);
                assert_eq!(m.workspace.expanded.as_deref(), Some(ID));
                m.confirm.is_some()
            })
        });
    };
    view.update(cx, |v, cx| {
        v.manage_local(path, project.to_str().unwrap().to_owned(), true, cx)
    });
    wait_for_review(cx);
    view.update(cx, |v, cx| {
        v.manage.as_mut().unwrap().dismiss_review(cx);
        v.open_resource(PackagesTab::UserPackages, cx);
    });
    settle(cx);
    assert_eq!(fs::read(&manifest).unwrap(), before);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.packages.as_ref().unwrap().local.expanded.as_deref(),
            Some(path)
        )
    });
    // Exercise Add to project from the restored second row and pick Sample.
    cx.simulate_click(point(px(1317.), px(396.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let menu = v.packages.as_ref().unwrap().local.menu.as_ref().unwrap();
        assert!(menu.projects);
        assert_eq!(menu.path, path);
    });
    cx.simulate_click(point(px(1240.), px(470.)), Modifiers::default());
    wait_for_review(cx);
    view.update(cx, |v, cx| {
        v.manage.as_mut().unwrap().apply_with_backup(false, cx)
    });
    drive_until(cx, "install selected folder", |cx| {
        view.read_with(cx, |v, _| {
            let m = v.manage.as_ref().unwrap();
            m.op.is_none() && !m.is_loading()
        })
    });
    let installed = project.join("Packages").join(ID).join("source.txt");
    assert_eq!(fs::read_to_string(&installed).unwrap(), "two");
    let after = fs::read(&manifest).unwrap();
    assert_ne!(before, after);
    view.update(cx, |v, cx| v.open_resource(PackagesTab::UserPackages, cx));
    settle(cx);
    view.update(cx, |v, cx| {
        let s = v.packages.as_mut().unwrap();
        let projects = eligible_projects(&v.state);
        let rows = s.local_results(&projects);
        assert!(rows.rows.iter().all(|r| r.available.is_empty()));
        assert_eq!(rows.counts, [2, 2, 0]);
        assert!(rows.rows.iter().all(|r| r.ambiguous));
        s.open_remove_user_package("Studio".into(), path.to_owned());
        s.confirm_remove_user_package();
        cx.notify();
    });
    settle(cx);
    assert_eq!(fs::read_to_string(two.join("source.txt")).unwrap(), "two");
    assert_eq!(fs::read_to_string(installed).unwrap(), "two");
    assert_eq!(fs::read(manifest).unwrap(), after);
    view.update(cx, |v, cx| {
        let s = v.packages.as_mut().unwrap();
        s.set_search("example avatar".into());
        let rows = s.local_results(&eligible_projects(&v.state));
        assert_eq!(rows.counts, [1, 1, 0]);
        assert_eq!(rows.rows[0].folder.path, one.to_str().unwrap());
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_click(point(px(1383.), px(176.)), Modifiers::default());
    settle(cx);
    assert!(env.config.get().hide_local_user_packages);
    cx.simulate_click(point(px(474.), px(270.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(474.), px(393.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.manage.as_ref().unwrap().search, ID));
    drive_until(cx, "manage installed copy", |cx| {
        view.read_with(cx, |v, _| !v.manage.as_ref().unwrap().is_loading())
    });
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert_eq!(m.rows.len(), 1);
        assert!(m.op.is_none() && m.confirm.is_none());
    });

    // Removing the last source and registering the installed version again
    // must rediscover it even with user packages hidden in Manage.
    view.update(cx, |v, cx| v.open_resource(PackagesTab::UserPackages, cx));
    settle(cx);
    view.update(cx, |v, cx| {
        let s = v.packages.as_mut().unwrap();
        s.open_remove_user_package("Studio".into(), one.to_str().unwrap().into());
        s.confirm_remove_user_package();
        cx.notify();
    });
    settle(cx);
    view.update(cx, |v, cx| {
        let s = v.packages.as_mut().unwrap();
        assert!(s.user_packages_load_state().data().unwrap().is_empty());
        s.picked(
            crate::packages::PickKind::AddUserPackages,
            vec![two.clone()],
        );
        cx.notify();
    });
    settle(cx);
    view.update(cx, |v, cx| {
        v.packages.as_mut().unwrap().register_folders();
        cx.notify();
    });
    settle(cx);
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert!(s.local_hidden());
        let rows = s.local_results(&eligible_projects(&v.state));
        assert_eq!(rows.counts, [1, 1, 0]);
        assert_eq!(rows.rows[0].folder.path, path);
        assert!(!rows.rows[0].ambiguous);
        assert_eq!(
            rows.rows[0].installed[0].0.path(),
            project.to_str().unwrap()
        );
    });
}
pub(in crate::projects_view::library) fn seeded_view(env: AppEnv) -> ProjectsView {
    use alcom_core::dto::{TauriBasePackageInfo, TauriVersion};
    let mut v = ProjectsView::new(env.clone());
    v.setup = None;
    v.state = ProjectListState::Loaded(seeded_projects());
    let projects = eligible_projects(&v.state);
    assert_eq!(projects.len(), 2, "legacy projects are omitted");
    let version = |major| TauriVersion {
        major,
        minor: 0,
        patch: 0,
        pre: String::new(),
        build: String::new(),
    };
    let folders = [1, 2].map(|major| TauriUserPackage {
        path: format!("/tools/folder-v{major}"),
        package: TauriBasePackageInfo {
            name: ID.into(),
            display_name: Some("Studio Tools".into()),
            description: Some("Tools for worlds".into()),
            version: version(major),
            unity: Some((if major == 1 { 2022 } else { 6000 }, 3)),
            keywords: vec![],
            changelog_url: None,
            documentation_url: None,
            vpm_dependencies: vec![],
            legacy_packages: vec![],
            is_yanked: false,
        },
    });
    let mut s = PackagesScreen::new(env);
    s.seed_local(folders.into());
    let paths = projects.iter().map(|p| p.path().to_owned()).collect();
    let usage = projects
        .iter()
        .map(|p| {
            let mut installed = HashMap::new();
            if p.name() == "AvatarWorld" {
                installed.insert(ID.into(), version(1));
            }
            (
                p.path().to_owned(),
                local::ProjectUsage {
                    unity: (2022, 3),
                    installed,
                },
            )
        })
        .collect();
    s.local.seed(paths, usage);
    v.packages = Some(s);
    v
}

#[gpui::test]
async fn expand_choose_filter_search_and_cancel(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| seeded_view(env));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    cx.simulate_click(point(px(420.), px(242.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert_eq!(s.local.expanded.as_deref(), Some("/tools/folder-v1"));
        let rows = s.local_results(&eligible_projects(&v.state));
        assert_eq!(rows.counts, [2, 1, 1]);
        assert_eq!(rows.rows[0].available.len(), 1);
        assert_eq!(rows.rows[0].available[0].name(), "MyWorld");
        assert!(
            rows.rows[1].available.is_empty(),
            "an incompatible package is unavailable"
        );
    });
    cx.simulate_click(point(px(1310.), px(321.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(
            v.packages
                .as_ref()
                .unwrap()
                .local
                .menu
                .as_ref()
                .unwrap()
                .projects
        )
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(1374.), px(241.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(1270.), px(404.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx,|v,_|{
        let s=v.packages.as_ref().unwrap();
        assert!(s.local.menu.is_none());
        assert!(matches!(s.dialog(),Some(PackagesDialog::RemoveUserPackage(d)) if d.path=="/tools/folder-v1"));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(874.), px(117.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        let rows = s.local_results(&eligible_projects(&v.state));
        assert_eq!(rows.rows.len(), 1);
        assert_eq!(rows.rows[0].version, "2.0.0");
    });
    cx.simulate_click(point(px(771.), px(117.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(370.), px(114.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("Avatar");
    cx.simulate_input("world");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let rows = v
            .packages
            .as_ref()
            .unwrap()
            .local_results(&eligible_projects(&v.state));
        assert_eq!(rows.counts, [1, 1, 0]);
        assert_eq!(rows.rows[0].version, "1.0.0");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(1317.), px(51.)), Modifiers::default());
    cx.run_until_parked();
    let candidate = folder(dir.path(), "new", "3.0.0");
    cx.simulate_path_prompt_response(|_| Some(vec![candidate]));
    drive_until(cx, "folder review", |cx| {
        view.read_with(cx, |v, _| {
            v.packages.as_ref().unwrap().local.review.is_some()
        })
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert!(!s.local_dialog_open() && !s.local_busy());
        assert_eq!(s.user_packages_load_state().data().unwrap().len(), 2);
    });
}
/// The list can still point to known installs when part of a library is offline.
#[test]
fn incomplete_usage_never_marks_a_package_unused() {
    let (env, _dir, _runtime) = test_env();
    let mut view = seeded_view(env);
    let projects = eligible_projects(&view.state);
    let s = view.packages.as_mut().unwrap();
    s.local.seed(
        projects.iter().map(|p| p.path().to_owned()).collect(),
        HashMap::new(),
    );
    assert_eq!(s.local.skipped(), 2);
    assert!(!s.local.usage_known());
    let rows = s.local_results(&projects);
    assert_eq!(rows.counts, [2, 0, 0]);
    assert!(rows.rows.iter().all(|r| r.available.is_empty()));
    s.local.filter = local::Filter::Unused;
    assert!(s.local_results(&projects).rows.is_empty());
    s.local.filter = local::Filter::All;
    s.set_search("folder-v1".into());
    assert_eq!(s.local_results(&projects).rows.len(), 1);
}
