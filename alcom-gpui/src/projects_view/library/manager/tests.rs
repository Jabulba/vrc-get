// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    manage::{
        changes::{CreateChangesCommand, create_changes_command},
        view::ManageData,
        workspace::{FilterChange, Plans},
    },
    projects_view::tests::{create_test_project, drive_until, seeded_projects, test_env},
};
use alcom_core::{
    dto::{TauriBasePackageInfo, TauriPackage, TauriPackageSource, TauriVersion},
    operations::project::{
        TauriPackageChange, TauriPendingProjectChanges, TauriPrereleasePreference,
        TauriRemoveReason,
    },
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, size};

fn package(id: &str, major: u64, minor: u64, pre: &str) -> TauriPackage {
    TauriPackage {
        source: TauriPackageSource::LocalUser,
        base: TauriBasePackageInfo {
            name: id.into(),
            display_name: Some(id.into()),
            description: Some("A package".into()),
            keywords: vec![],
            version: TauriVersion {
                major,
                minor,
                patch: 0,
                pre: pre.into(),
                build: String::new(),
            },
            unity: None,
            changelog_url: None,
            documentation_url: None,
            vpm_dependencies: vec![],
            legacy_packages: vec![],
            is_yanked: false,
        },
    }
}

pub(in crate::projects_view::library) fn catalog(env: AppEnv) -> ManageScreen {
    use alcom_core::operations::{
        packages::TauriRepositoriesInfo, project::TauriProjectDetails, settings::TauriUnityVersions,
    };
    let mut m = ManageScreen::new("/home/tester/Projects/MyWorld".into(), env);
    let mut installed = vec![
        package("com.vrchat.base", 3, 8, ""),
        package("toolkit", 1, 0, ""),
        package("current", 2, 0, ""),
        package("minor", 1, 0, ""),
    ];
    installed[1]
        .base
        .vpm_dependencies
        .push("com.vrchat.base".into());
    let installed_packages = installed
        .into_iter()
        .map(|p| (p.base.name.clone(), p.base))
        .collect();
    m.seed_for_capture(
        ManageData {
            details: TauriProjectDetails {
                unity: (2022, 3),
                unity_str: "2022.3.62f1".into(),
                unity_revision: None,
                installed_packages,
                should_resolve: false,
                display_name: None,
            },
            packages: vec![
                package("com.vrchat.base", 3, 9, ""),
                package("toolkit", 2, 0, ""),
                package("toolkit", 2, 1, "beta.1"),
                package("current", 1, 0, ""),
                package("current", 2, 1, "beta.2"),
                package("minor", 1, 1, ""),
                package("extra", 1, 0, ""),
            ],
            repositories: TauriRepositoriesInfo {
                user_repositories: vec![],
                hidden_user_repositories: vec![],
                hide_local_user_packages: false,
                show_prerelease_packages: false,
                use_official_repository: false,
                use_curated_repository: false,
            },
            unity_versions: TauriUnityVersions {
                unity_paths: vec![],
                recommended_version: "2022.3.62f1".into(),
                install_recommended_version_link: String::new(),
                recommended_6000_0_version: "6000.0.38f1".into(),
                install_recommended_6000_0_version_link: String::new(),
            },
        },
        None,
    );
    m
}

#[test]
fn stable_beta_and_major_targets_are_scoped_and_never_downgrade() {
    let (env, _dir, _runtime) = test_env();
    let mut m = catalog(env);
    let results = Results::new(&m);
    assert_eq!(results.counts, [5, 4, 3]);
    let scope = Scope::new(&m, &results);
    assert!(!scope.summary().beta);
    let plans = Plans::new(&scope, m.load.data().unwrap());
    assert!(plans.has_beta() && plans.has_major() && plans.sdk_breaking(false));
    let targets = |beta, skip| {
        let op = plans.operation(beta, skip).unwrap();
        let CreateChangesCommand::InstallPackages {
            installs,
            prerelease_preference,
        } = create_changes_command(&op)
        else {
            panic!()
        };
        assert_eq!(
            prerelease_preference,
            if beta {
                TauriPrereleasePreference::Prerelease
            } else {
                TauriPrereleasePreference::Stable
            }
        );
        installs
    };
    assert_eq!(targets(false, false).len(), 3);
    assert_eq!(targets(false, true), [("minor".into(), "1.1.0".into())]);
    assert_eq!(targets(true, false).len(), 4);
    assert!(targets(true, true).contains(&("current".into(), "2.1.0-beta.2".into())));
    assert!(!m.load.data().unwrap().repositories.show_prerelease_packages);
    m.set_show_prerelease(true);
    assert!(Scope::new(&m, &Results::new(&m)).summary().beta);
    m.selected = vec!["extra".into()];
    let one = Scope::new(&m, &Results::new(&m)).summary();
    assert!(one.installs && !one.upgrades && !one.beta);
    m.selected = vec!["toolkit".into()];
    let scope = Scope::new(&m, &Results::new(&m));
    assert!(
        Plans::new(&scope, m.load.data().unwrap())
            .operation(false, true)
            .is_none()
    );
}

#[test]
fn search_matches_id_display_name_and_keywords_only_for_listed_packages() {
    let (env, _dir, _runtime) = test_env();
    let mut m = catalog(env);
    let extra = m.rows.iter().position(|row| row.id == "extra").unwrap();
    m.rows[extra].display_name = "Lighting Tools".into();
    m.rows[extra].keywords = vec!["Shader".into()];
    for query in ["EXTRA", " lighting ", "SHAD"] {
        m.search = query.into();
        assert_eq!(Results::new(&m).visible, [extra]);
    }
    m.set_hide_local(true);
    m.search = "extra".into();
    assert!(Results::new(&m).visible.is_empty());
}

#[test]
fn a_range_with_an_anchor_outside_the_results_toggles_only_its_target() {
    let (env, _dir, _runtime) = test_env();
    let mut m = catalog(env);
    let toolkit = m.rows.iter().position(|r| r.id == "toolkit").unwrap();
    Results::new(&m).mark(&mut m, Some(toolkit), false);

    // A normal search clears the anchor. Keep it here to exercise the
    // table's fallback when the visible rows change under a selection.
    m.search = "n".into();
    let filtered = Results::new(&m);
    let [current, minor] = filtered.visible[..] else {
        panic!("expected two matches");
    };
    assert_eq!(m.rows[current].id, "current");
    assert_eq!(m.rows[minor].id, "minor");
    filtered.mark(&mut m, Some(minor), true);
    assert_eq!(m.selected, ["toolkit", "minor"]);
}

#[test]
fn selection_survives_search_tabs_and_source_changes_without_widening() {
    let (env, _dir, _runtime) = test_env();
    let mut m = catalog(env);
    m.search = "tool".into();
    let visible = Results::new(&m);
    assert_eq!(visible.counts, [1, 1, 1]);
    let scope = Scope::new(&m, &visible);
    assert!(scope.searched && !scope.selected);
    assert_eq!(scope.installed_ids(true), ["toolkit"]);
    visible.mark(&mut m, None, false);
    m.search = "VRCHAT".into();
    m.change_package_tab(Tab::Updates);
    let sdk = Results::new(&m);
    assert_eq!((sdk.marked, sdk.selected), (0, 1));
    sdk.mark(&mut m, None, false);
    let scope = Scope::new(&m, &Results::new(&m));
    assert_eq!(scope.installed_ids(false), ["com.vrchat.base", "toolkit"]);
    assert!(scope.selected);
    m.set_hide_local(true);
    m.search.clear();
    m.change_package_tab(Tab::Installed);
    let visible = Results::new(&m);
    assert_eq!(visible.counts, [4, 4, 0]);
    assert!(Scope::new(&m, &visible).installed_ids(true).is_empty());
    assert_eq!(Scope::new(&m, &visible).installed_ids(false).len(), 2);
    m.set_hide_local(false);
    m.selected = vec!["temporarily-unavailable".into()];
    assert!(Scope::new(&m, &Results::new(&m)).rows.is_empty());
}

#[gpui::test]
async fn hiding_prereleases_keeps_the_installed_unity_six_sdk_compatible(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        let mut m = catalog(env);
        let data = m.load.data_mut().unwrap();
        let mut stable = package("com.vrchat.base", 3, 10, "");
        stable.base.unity = Some((2022, 3));
        let mut beta = package("com.vrchat.base", 3, 11, "beta.3");
        beta.base.unity = Some((6000, 0));
        let mut old = package("com.vrchat.avatars", 3, 10, "");
        old.base.unity = Some((2022, 3));
        data.details.unity = (6000, 0);
        data.details.unity_str = "6000.0.67f1".into();
        data.details.installed_packages = [&beta, &old]
            .into_iter()
            .map(|p| (p.base.name.clone(), p.base.clone()))
            .collect();
        data.packages = vec![stable, beta, old];
        m.set_show_prerelease(false);
        v.manage = Some(m);
        v
    });
    cx.simulate_resize(size(px(1240.), px(681.)));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("package-status-com.vrchat.base-Incompatible")
            .is_none()
    );
    assert!(
        cx.debug_bounds("package-status-com.vrchat.base-Installed")
            .is_some()
    );
    assert!(
        cx.debug_bounds("package-status-com.vrchat.avatars-Incompatible")
            .is_some()
    );
    #[cfg(debug_assertions)]
    {
        use crate::projects_view::library::tests::navigation::{focused, tab_to};
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        tab_to(cx, "com.vrchat.base");
        assert_eq!(focused(cx)["description"], "Installed 3.11.0-beta.3.");
        tab_to(cx, "com.vrchat.avatars");
        assert_eq!(
            focused(cx)["description"],
            "Installed 3.10.0. Incompatible."
        );
    }
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert!(
            m.rows.iter().all(|r| r.latest.pkg().is_none()),
            "The filter still hides prereleases"
        );
    });
}

#[gpui::test]
async fn large_catalog_keeps_sdk_matches_in_order_and_selects_a_single_versioned_package(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        let mut m = catalog(env);
        let data = m.load.data_mut().unwrap();
        let avatars = package("com.vrchat.avatars", 3, 9, "").base;
        data.details.installed_packages = vec![(avatars.name.clone(), avatars)];
        data.packages = (0..1_000)
            .map(|i| {
                let mut pkg = package(&format!("dev.tool.{i:03}"), 2, 0, "");
                let sdk = if i % 2 == 0 {
                    "com.vrchat.worlds"
                } else {
                    "com.vrchat.avatars"
                };
                pkg.base.vpm_dependencies.push(sdk.into());
                pkg
            })
            .collect();
        data.packages.push(package("com.vrchat.worlds", 3, 9, ""));
        data.packages.push(package("dev.tool.999", 3, 0, "beta.1"));
        m.set_show_prerelease(true);
        v.manage = Some(m);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let rows = &v.manage.as_ref().unwrap().rows;
        assert_eq!(rows.len(), 501);
        assert_eq!(rows[0].id, "com.vrchat.avatars");
        assert_eq!(rows[1].id, "dev.tool.001");
        assert_eq!(rows[500].id, "dev.tool.999");
        assert_eq!(rows[500].unity_compatible.len(), 2);
    });
    cx.simulate_click(point(px(416.), px(272.)), Modifiers::default());
    #[cfg(debug_assertions)]
    {
        use crate::projects_view::library::tests::navigation::focused;
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        assert_eq!(focused(cx)["label"], "com.vrchat.avatars");
        cx.simulate_keystrokes("end");
        assert_eq!(focused(cx)["label"], "dev.tool.999");
        cx.simulate_keystrokes("up");
        assert_eq!(focused(cx)["label"], "dev.tool.997");
        cx.simulate_keystrokes("home");
        assert_eq!(focused(cx)["label"], "com.vrchat.avatars");
        cx.simulate_click(point(px(416.), px(272.)), Modifiers::default());
    }
    cx.simulate_input("tool.999");
    cx.run_until_parked();
    cx.simulate_click(point(px(290.), px(385.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert_eq!(Results::new(m).visible, vec![500]);
        assert_eq!(m.selected, ["dev.tool.999"]);
    });
}

fn open_catalog(
    cx: &mut TestAppContext,
    env: AppEnv,
) -> (Entity<ProjectsView>, &mut VisualTestContext) {
    cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.language = Language::En;
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.manage = Some(catalog(env));
        v
    })
}

#[gpui::test]
async fn shift_click_clears_a_reverse_range_and_restarts_after_search(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = open_catalog(cx, env);
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let select = |cx: &mut VisualTestContext, id, shift| {
        let position = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(
            position,
            Modifiers {
                shift,
                ..Default::default()
            },
        );
        cx.run_until_parked();
        view.read_with(cx, |v, _| v.manage.as_ref().unwrap().selected.clone())
    };

    // The first Shift-click has no anchor. The next two cover the same
    // three rows in opposite directions.
    assert_eq!(select(cx, "select-toolkit", true), ["toolkit"]);
    assert_eq!(
        select(cx, "select-minor", true),
        ["toolkit", "current", "minor"]
    );
    assert!(select(cx, "select-toolkit", true).is_empty());

    select(cx, "select-toolkit", false);
    let search = cx.debug_bounds("alcom-manage-search").unwrap().center();
    cx.simulate_click(search, Modifiers::default());
    cx.simulate_input("n");
    cx.run_until_parked();
    assert!(cx.debug_bounds("select-toolkit").is_none());
    assert!(cx.debug_bounds("select-current").is_some());
    assert_eq!(select(cx, "select-minor", true), ["toolkit", "minor"]);
}

#[gpui::test]
async fn native_table_details_shift_select_filters_and_back(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.manage = Some(catalog(env.clone()));
        v.library.favorites = true;
        v.search_query = "world".into();
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    cx.simulate_click(point(px(414.), px(385.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.manage.as_ref().unwrap().workspace.expanded.as_deref(),
            Some("com.vrchat.base")
        )
    });
    cx.simulate_click(point(px(414.), px(385.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(290.), px(385.)), Modifiers::default());
    cx.simulate_click(
        point(px(290.), px(516.)),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.manage.as_ref().unwrap().selected.len(), 3)
    });
    cx.simulate_click(point(px(1386.), px(224.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.manage.as_ref().unwrap().workspace.bulk_menu.is_some())
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(1300.), px(274.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert!(m.workspace.filters.is_some());
        assert!(m.workspace.bulk_menu.is_none());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(860.), px(276.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert_eq!(m.workspace.tab, Tab::Updates);
        assert!(m.workspace.filters.is_none());
    });
    cx.simulate_click(point(px(416.), px(272.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("tool");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert_eq!(m.search, "tool");
        assert_eq!(Results::new(m).visible.len(), 1);
    });
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.manage.as_ref().unwrap().search, "too")
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.manage.as_ref().unwrap().search, ""));
    cx.simulate_click(point(px(301.), px(39.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.manage.is_none() && v.library.favorites);
        assert_eq!(v.search_query, "world");
    });
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_search(window, cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("avatar");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.search_query, "avatar"));
}

#[gpui::test]
async fn dependency_warning_and_apply_delay_use_the_resolved_changes(cx: &mut TestAppContext) {
    let (env, _dir, _runtime) = test_env();
    let view = cx.new(|_| ProjectsView::new(env.clone()));
    view.update(cx, |_, cx| {
        let mut m = catalog(env);
        let id = "com.vrchat.base";
        let op = RequestedOperation::BulkRemoved {
            package_ids: vec![id.into()],
        };
        let mut changes = TauriPendingProjectChanges {
            changes_version: 1,
            package_changes: vec![(
                id.into(),
                TauriPackageChange::Remove(TauriRemoveReason::Requested),
            )],
            conflicts: vec![],
            skipped_missing: vec![],
            remove_legacy_files: vec![],
            remove_legacy_folders: vec![],
        };
        m.open_confirm(changes, op.clone(), cx);
        let plan = m.confirm.as_ref().unwrap();
        assert_eq!(
            plan.missing_after_removal,
            ["toolkit still requires com.vrchat.base."]
        );
        assert!(!plan.accepts_clicks());
        m.apply_with_backup(false, cx);
        changes = m.confirm.take().unwrap().changes;
        changes.package_changes.push((
            "toolkit".into(),
            TauriPackageChange::Remove(TauriRemoveReason::Requested),
        ));
        m.open_confirm(changes, op, cx);
        let plan = m.confirm.as_ref().unwrap();
        assert!(plan.missing_after_removal.is_empty());
        assert!(plan.accepts_clicks());
    });
}

/// Resolve two local versions through the same cache as a real project. Keep
/// the network disabled and the library, package folders and backups temporary.
#[gpui::test]
async fn real_resolver_replans_and_only_applies_after_a_successful_backup(cx: &mut TestAppContext) {
    use crate::manage::view::{ManageEffect, OpPhase};
    use std::fs;
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let project = create_test_project(dir.path(), "Local");
    let package = "com.example.local";
    let manifest = project.join("Packages/vpm-manifest.json");
    let before = fs::read(&manifest).unwrap();
    let backups = dir.path().join("Backups");
    fs::write(&backups, "not a directory").unwrap();
    let versions = ["1.0.0", "1.1.0-beta.1"].map(|version| {
        let path = dir.path().join(version);
        fs::create_dir(&path).unwrap();
        let json = serde_json::json!({
            "name": package, "version": version, "displayName": "Local package", "url": ""
        });
        fs::write(path.join("package.json"), json.to_string()).unwrap();
        path.to_string_lossy().into_owned()
    });
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_official_repository(true);
        settings.set_ignore_curated_repository(true);
        settings.set_project_backup_path(backups.to_str().unwrap());
        settings.require_save();
        settings.save().await.unwrap();
        alcom_core::operations::packages::add_user_packages(
            &env.settings,
            &env.packages,
            &env.io,
            versions.to_vec(),
        )
        .await
        .unwrap();
    });
    let view = cx.new(|_| ProjectsView::new(env.clone()));
    view.update(cx, |v, cx| {
        v.open_manage(project.to_string_lossy().into_owned(), cx)
    });
    drive_until(cx, "local catalog", |cx| {
        view.read_with(cx, |v, _| !v.manage.as_ref().unwrap().is_loading())
    });
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        assert_eq!(m.rows.len(), 1, "{:?}", m.load);
        m.change_filters(FilterChange::Prerelease(true), cx);
    });
    drive_until(cx, "filter write", |cx| {
        view.read_with(cx, |v, _| !v.manage.as_ref().unwrap().is_loading())
    });
    assert!(
        runtime
            .block_on(env.settings.load(&env.io))
            .unwrap()
            .show_prerelease_packages()
    );
    view.update(cx, |v, cx| {
        v.manage
            .as_mut()
            .unwrap()
            .change_filters(FilterChange::Reset, cx)
    });
    drive_until(cx, "reset filters", |cx| {
        view.read_with(cx, |v, _| !v.manage.as_ref().unwrap().is_loading())
    });
    let settle = |cx: &mut TestAppContext| {
        drive_until(cx, "local resolver", |cx| {
            view.update(cx, |v, cx| {
                let m = v.manage.as_mut().unwrap();
                let effects = m.drain(&v.env.locales, v.language, cx);
                assert!(
                    !effects.iter().any(|e| matches!(e, ManageEffect::Reload)),
                    "resolver failed"
                );
                m.confirm.is_some()
            })
        });
    };
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        m.selected = vec![package.into()];
        m.review_scope(false, cx);
    });
    settle(cx);
    let stable_version = view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        let plan = m.confirm.as_ref().unwrap();
        assert!(!plan.prerelease);
        let version = plan.changes.changes_version;
        m.replan(true, false, cx);
        assert!(m.confirm.is_none());
        version
    });
    settle(cx);
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        let plan = m.confirm.as_ref().unwrap();
        assert_ne!(stable_version, plan.changes.changes_version);
        assert!(plan.prerelease && plan.needs_check);
        m.dismiss_review(cx);
        assert_eq!(m.selected, [package]);
        assert!(m.confirm.is_none() && m.op.is_none());
    });
    assert!(
        !runtime
            .block_on(env.settings.load(&env.io))
            .unwrap()
            .show_prerelease_packages()
    );
    let begin = |cx: &mut TestAppContext| {
        view.update(cx, |v, cx| {
            let m = v.manage.as_mut().unwrap();
            m.selected = vec![package.into()];
            m.review_scope(false, cx);
        });
        settle(cx);
        view.update(cx, |v, cx| {
            v.manage.as_mut().unwrap().apply_with_backup(true, cx)
        });
    };
    let drain_apply = |cx: &mut TestAppContext| {
        view.update(cx, |v, cx| {
            let m = v.manage.as_mut().unwrap();
            m.drain(&v.env.locales, v.language, cx);
            m.op.is_none()
        })
    };

    begin(cx);
    drive_until(cx, "failed backup", drain_apply);
    assert_eq!(fs::read(&manifest).unwrap(), before);
    fs::remove_file(&backups).unwrap();

    // The worker has finished the ZIP, but GPUI still offers Cancel.
    // A cancellation in that window must leave the project untouched.
    begin(cx);
    drive_until(cx, "completed backup before the next frame", |cx| {
        view.read_with(cx, |v, _| {
            v.manage
                .as_ref()
                .unwrap()
                .op
                .as_ref()
                .unwrap()
                .token
                .is_finished()
        })
    });
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        m.dismiss_review(cx);
        assert!(m.op.is_none());
        assert_eq!(m.selected, [package]);
    });
    assert_eq!(fs::read(&manifest).unwrap(), before);
    assert!(!project.join("Packages").join(package).exists());
    assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    fs::rename(&backups, dir.path().join("Previous")).unwrap();

    begin(cx);
    drive_until(cx, "handed off to the installer", |cx| {
        assert!(!drain_apply(cx), "backup failed before install");
        view.read_with(cx, |v, _| {
            matches!(
                v.manage.as_ref().unwrap().op.as_ref().unwrap().phase,
                OpPhase::Applying(_)
            )
        })
    });
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        m.dismiss_review(cx);
        assert!(m.op.is_some(), "Escape interrupted an active install");
    });
    drive_until(cx, "apply settled", drain_apply);
    assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    let value: serde_json::Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    assert_eq!(value["locked"][package]["version"], "1.0.0");
    // Exercise the Reinstall all path using the actual manifest we just wrote.
    view.update(cx, |v, cx| v.manage.as_mut().unwrap().load(cx));
    drive_until(cx, "installed package", |cx| {
        view.read_with(cx, |v, _| !v.manage.as_ref().unwrap().is_loading())
    });
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        let package_ids = Scope::new(m, &Results::new(m)).installed_ids(true);
        assert_eq!(package_ids, [package]);
        m.request_operation(RequestedOperation::BulkReinstalled { package_ids }, cx);
    });
    settle(cx);
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        let plan = m.confirm.as_ref().unwrap();
        assert_eq!(plan.changes.package_changes.len(), 1);
        assert_eq!(
            plan.grouped[0].0,
            crate::manage::changes::PackageChangeCategory::Reinstall
        );
        m.dismiss_review(cx);
    });
    assert!(
        project
            .join("Packages")
            .join(package)
            .join("package.json")
            .exists()
    );
}
#[gpui::test]
async fn cancelled_migration_backup_cannot_complete_a_retry(cx: &mut TestAppContext) {
    use crate::background::TaskEvent;
    use crate::manage::{
        migration::ProjectBackupType,
        migration_flow::{MigrationFlow, MigrationPhase},
    };
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let path = create_test_project(dir.path(), "Migration")
        .to_string_lossy()
        .into_owned();
    runtime.block_on(async {
        let mut edit = env.settings.load_mut(&env.io).await.unwrap();
        edit.set_project_backup_path(dir.path().join("Backups").to_str().unwrap());
        edit.require_save();
        edit.save().await.unwrap();
    });
    let view = cx.new(|_| {
        let mut v = ProjectsView::new(env.clone());
        v.manage = Some(catalog(env.clone()));
        v
    });
    let start = |m: &mut ManageScreen, cx: &mut Context<ProjectsView>| {
        let mut flow = MigrationFlow::new(
            "2022.3.62f1".into(),
            "2019.4.31f1".into(),
            true,
            true,
            &m.load.data().unwrap().unity_versions,
            path.clone(),
        );
        flow.backup_type = Some(ProjectBackupType::BackupArchive);
        m.migration = Some(flow);
        m.advance_after_deps(cx);
    };
    // Finish the first worker without pumping GPUI, then cancel and restart
    // while all of its progress and the terminal event are still queued.
    let worker = view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        start(m, cx);
        m.migration
            .as_mut()
            .unwrap()
            .operation
            .take()
            .unwrap()
            .into_join_handle()
    });
    runtime.block_on(worker).unwrap();
    view.update(cx, |v, cx| v.manage.as_mut().unwrap().cancel_migration(cx));
    let held = runtime.block_on(env.settings.load_mut(&env.io)).unwrap();
    view.update(cx, |v, cx| start(v.manage.as_mut().unwrap(), cx));
    cx.run_until_parked();
    view.update(cx, |v, cx| {
        let m = v.manage.as_mut().unwrap();
        let MigrationPhase::BackingUp { queue, .. } = &m.migration.as_ref().unwrap().phase else {
            panic!()
        };
        assert!(
            queue
                .iter()
                .all(|event| matches!(event, TaskEvent::Started)),
            "A cancelled backup delivered events to its retry"
        );
        m.cancel_migration(cx);
    });
    drop(held);
}

#[gpui::test]
async fn unity_migration_previews_the_next_free_folder(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, _runtime) = test_env();
    let source = create_test_project(dir.path(), "Beacon");
    std::fs::create_dir(dir.path().join("Beacon-Migrated")).unwrap();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        let mut m = catalog(env);
        m.project_path = source.to_string_lossy().into_owned();
        m.load.data_mut().unwrap().unity_versions.unity_paths =
            vec![("/opt/editor".into(), "6000.0.67f1".into(), false)];
        v.manage = Some(m);
        v
    });
    view.update(cx, |v, cx| {
        v.manage
            .as_mut()
            .unwrap()
            .start_migration("6000.0.67f1".into(), true, v.language, cx);
    });
    drive_until(cx, "migration destination", |cx| {
        view.read_with(cx, |v, _| {
            v.manage
                .as_ref()
                .unwrap()
                .migration
                .as_ref()
                .unwrap()
                .copy_preview
                .is_some()
        })
    });
    assert!(
        cx.debug_bounds("migration-folder-Beacon-Migrated")
            .is_none()
    );
    assert!(
        cx.debug_bounds("migration-folder-Beacon-Migrated-1")
            .is_some()
    );
    assert!(!dir.path().join("Beacon-Migrated-1").exists());
}

#[gpui::test]
async fn successful_unity_migration_opens_the_migrated_copy(cx: &mut TestAppContext) {
    use crate::background::TaskEvent;
    use crate::manage::{
        migration::{MigrationFinalizeOutcome, ProjectBackupType},
        migration_flow::{MigrationFlow, MigrationPhase},
    };
    use std::path::Path;

    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = create_test_project(dir.path(), "Beacon");
    let copy = create_test_project(dir.path(), "Beacon-Migrated-1");
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_official_repository(true);
        settings.set_ignore_curated_repository(true);
        settings.require_save();
        settings.save().await.unwrap();
        alcom_core::operations::projects::add_projects_from_paths(
            &env.settings,
            &env.io,
            vec![
                source.to_str().unwrap().into(),
                copy.to_str().unwrap().into(),
            ],
        )
        .await
        .unwrap();
    });
    // GPUI registers the copy as a 2022 project before Unity imports it.
    std::fs::write(
        copy.join("ProjectSettings/ProjectVersion.txt"),
        "m_EditorVersion: 6000.0.67f1\nm_EditorVersionWithRevision: 6000.0.67f1 (78a1c2bbeb6a)\n",
    )
    .unwrap();
    // Resume at the editor's exit so the test can run without Unity installed.
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        let mut m = catalog(env);
        m.project_path = source.to_string_lossy().into_owned();
        let mut flow = MigrationFlow::new(
            "6000.0.67f1".into(),
            "2022.3.6f1".into(),
            true,
            true,
            &m.load.data().unwrap().unity_versions,
            m.project_path.clone(),
        );
        flow.backup_type = Some(ProjectBackupType::Copy);
        flow.migrate_project_path = copy.to_string_lossy().into_owned();
        flow.phase = MigrationPhase::CallingUnity {
            output: Default::default(),
            queue: vec![TaskEvent::Finished(Ok(
                MigrationFinalizeOutcome::FinishedSuccessfully,
            ))],
        };
        m.migration = Some(flow);
        v.manage = Some(m);
        v
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let m = v.manage.as_ref().unwrap();
        assert!(m.migration.is_none());
        assert_eq!(Path::new(&m.project_path), copy);
    });
    drive_until(cx, "the copy in Manage and the project list", |cx| {
        view.read_with(cx, |v, _| {
            !v.loading() && v.manage.as_ref().unwrap().load.data().is_some()
        })
    });
    view.read_with(cx, |v, _| {
        let data = v.manage.as_ref().unwrap().load.data().unwrap();
        assert_eq!(data.details.unity_str, "6000.0.67f1");
        let ProjectListState::Loaded(list) = &v.state else {
            panic!("The library did not refresh after migration");
        };
        for (path, expected) in [(source, "2022.3.6f1"), (copy, "6000.0.67f1")] {
            let project = list
                .projects()
                .iter()
                .find(|p| Path::new(p.path()) == path)
                .unwrap();
            assert_eq!(
                project.unity(),
                expected,
                "Open Unity uses the library version"
            );
        }
    });
}

#[gpui::test]
async fn escape_cannot_dismiss_unity_while_it_is_importing(cx: &mut TestAppContext) {
    use crate::manage::migration_flow::{MigrationFlow, MigrationPhase};
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        let mut m = catalog(env.clone());
        let mut flow = MigrationFlow::new(
            "2022.3.62f1".into(),
            "2019.4.31f1".into(),
            true,
            true,
            &m.load.data().unwrap().unity_versions,
            m.project_path.clone(),
        );
        flow.phase = MigrationPhase::CallingUnity {
            output: Default::default(),
            queue: vec![],
        };
        m.migration = Some(flow);
        v.manage = Some(m);
        v
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| {
        assert!(
            v.manage.as_ref().unwrap().migration.is_some(),
            "Unity is still importing"
        )
    });
    assert!(cx.debug_bounds("close-source-dialog").is_none());
}

#[cfg(debug_assertions)]
fn assert_migration_action(tree: &serde_json::Value, label: &str) {
    // Manage can have another Migrate button behind the confirmation dialog.
    let id = format!("{:?}", gpui::ElementId::from("confirm-migration"));
    let button = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .find(|node| node["element_id"] == id)
        .expect("the confirmation button must be accessible");
    assert_eq!(button["aria"]["role"], "Button");
    assert_eq!(button["aria"]["label"], label);
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn in_place_editor_changes_explain_the_risk_before_confirmation(cx: &mut TestAppContext) {
    use crate::manage::migration_flow::MigrationFlow;
    use crate::projects_view::library::tests::navigation;

    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = open_catalog(cx, env);
    cx.simulate_resize(size(px(1120.), px(780.)));
    cx.simulate_accessibility_activation();
    let older = "2022.3.6f1";
    let newer = "2022.3.22f1";
    let legacy = "2019.4.31f1";
    let change = "Change version";
    let version = "migration.version_warning";
    let downgrade = "migration.downgrade_warning";
    let edition = "migration.edition_warning";
    let sdk = "migration.sdk_warning";
    for (from, to, vrc, action, warning, unsupported) in [
        (older, newer, true, "Migrate", version, false),
        (newer, older, true, change, downgrade, false),
        ("2022.3.22f1c1", newer, true, change, edition, false),
        (legacy, "2022.3.99f1", true, change, sdk, true),
        (legacy, newer, false, change, version, false),
    ] {
        view.update(cx, |v, cx| {
            let m = v.manage.as_mut().unwrap();
            let data = m.load.data_mut().unwrap();
            data.details.unity_str = from.into();
            data.unity_versions.unity_paths = vec![("/opt/editor".into(), to.into(), false)];
            m.migration = Some(MigrationFlow::new(
                to.into(),
                from.into(),
                false,
                vrc,
                &data.unity_versions,
                m.project_path.clone(),
            ));
            cx.notify();
        });
        cx.run_until_parked();
        let tree = navigation::tree(cx);
        let nodes = tree["nodes"].as_object().unwrap();
        let has_message = |key| {
            nodes
                .values()
                .any(|n| n["aria"]["value"] == Language::En.ui(key))
        };
        assert_migration_action(&tree, action);
        let versions = format!("Unity {from} → {to}");
        assert!(nodes.values().any(|n| n["aria"]["value"] == versions));
        assert!(has_message(warning), "{from} to {to}: {warning}");
        assert!(has_message("migration.backup_warning"));
        assert_eq!(has_message("migration.unsupported_warning"), unsupported);
        for id in [
            "migration-Copy",
            "migration-BackupArchive",
            "migration-None",
        ] {
            assert!(cx.debug_bounds(id).is_none(), "unexpected option {id}");
        }
    }
}

#[gpui::test]
async fn migration_choices_stay_in_the_dialog_until_confirmed(cx: &mut TestAppContext) {
    use crate::manage::{
        migration::ProjectBackupType,
        migration_flow::{MigrationFlow, MigrationPhase},
    };
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.language = Language::En;
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        let mut m = catalog(env.clone());
        let mut versions = m.load.data().unwrap().unity_versions.clone();
        let target = "2022.3.22f1";
        versions.unity_paths = ["/opt/editor", "/opt/other"]
            .map(|path| (path.to_owned(), target.to_owned(), false))
            .into();
        m.migration = Some(MigrationFlow::new(
            target.into(),
            "2019.4.31f1".into(),
            true,
            true,
            &versions,
            m.project_path.clone(),
        ));
        v.manage = Some(m);
        v
    });
    cx.simulate_resize(size(px(420.), px(754.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    {
        use crate::projects_view::library::tests::navigation;
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        let tree = navigation::tree(cx);
        let nodes = tree["nodes"].as_object().unwrap();
        let warning = Language::En.ui("migration.changing_editor_sdk_can_break_scenes");
        assert!(nodes.values().any(|n| n["aria"]["value"] == warning));
        assert_migration_action(&tree, "Migrate");
        for label in ["Migrate a copy", "Back up and migrate", "Migrate in place"] {
            assert!(
                nodes.values().any(|node| node["aria"]["label"] == label),
                "{label}"
            );
        }
    }
    for id in [
        "close-source-dialog",
        "migration-Copy",
        "migration-BackupArchive",
        "migration-None",
        "confirm-migration",
    ] {
        let b = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert!(b.left() >= px(12.) && b.right() <= px(408.) && b.bottom() <= px(754.));
    }
    let select = cx.debug_bounds("migration-BackupArchive").unwrap();
    cx.simulate_click(select.center(), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let flow = v.manage.as_ref().unwrap().migration.as_ref().unwrap();
        assert_eq!(flow.backup_type, Some(ProjectBackupType::BackupArchive));
        assert!(matches!(flow.phase, MigrationPhase::ConfirmBackup { .. }));
        assert!(flow.operation.is_none());
    });
    let button = cx.debug_bounds("confirm-migration").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let flow = v.manage.as_ref().unwrap().migration.as_ref().unwrap();
        assert_eq!(flow.backup_type, Some(ProjectBackupType::BackupArchive));
        assert!(matches!(flow.phase, MigrationPhase::SelectUnity { .. }));
        assert!(flow.operation.is_none());
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| {
        assert!(v.manage.as_ref().unwrap().migration.is_none())
    });
}

#[gpui::test]
async fn missing_dependencies_scroll_above_the_actions_on_a_small_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        let mut m = catalog(env);
        m.missing_dependencies = Some(
            (0..30)
                .map(|i| (format!("com.example.missing{i}"), "1.2.0".into()))
                .collect(),
        );
        v.manage = Some(m);
        v
    });
    cx.simulate_resize(size(px(370.), px(480.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    {
        use crate::projects_view::library::tests::navigation::{focused, tree};
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        assert_eq!(focused(cx)["label"], "Missing dependencies");
        let dialog = tree(cx);
        let nodes = dialog["nodes"].as_object().unwrap();
        for message in [
            "ALCOM couldn't find these versions. Add a repository that has them and try again.",
            "Package com.example.missing0 1.2.0",
            "Package com.example.missing29 1.2.0",
        ] {
            assert!(
                nodes.values().any(|n| n["aria"]["value"] == message),
                "{message}"
            );
        }
    }
    let catalog = cx.debug_bounds("missing-dependencies-catalog").unwrap();
    let close = cx.debug_bounds("close-missing-dependencies").unwrap();
    assert!(catalog.right() <= close.left());
    assert!(catalog.bottom() <= px(480.));
    assert!(close.bottom() <= px(480.));
    cx.simulate_event(gpui::ScrollEvent {
        position: point(px(180.), px(240.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-2000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("missing-package-29").unwrap();
    assert!(last.top() >= px(0.) && last.bottom() <= close.top());
    assert_eq!(
        cx.debug_bounds("close-missing-dependencies").unwrap(),
        close
    );
    cx.simulate_click(close.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| {
        v.manage.as_ref().unwrap().missing_dependencies.is_none()
    }));
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn package_controls_expose_versions_and_the_upgrade_channel(cx: &mut TestAppContext) {
    use crate::projects_view::library::tests::navigation::{focused, tab_to};
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.manage = Some(catalog(env));
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    tab_to(cx, "Upgrade all");
    assert_eq!(focused(cx)["description"], "Stable only");
    view.update(cx, |v, cx| {
        v.manage.as_mut().unwrap().set_show_prerelease(true);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(focused(cx)["description"], "Includes betas");
    tab_to(cx, "com.vrchat.base");
    let row = focused(cx);
    let description = row["description"].as_str().unwrap();
    assert!(description.contains("Installed 3.8.0"));
    assert!(description.contains("Latest 3.9.0"));
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx)["label"], "Select version for com.vrchat.base");
    assert_eq!(focused(cx)["description"], "3.8.0");
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn keyboard_package_actions_keep_their_focus_across_renders(cx: &mut TestAppContext) {
    use crate::projects_view::library::tests::navigation::{focused, press, tab_to};
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.manage = Some(catalog(env.clone()));
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    tab_to(cx, "Select visible packages");
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx)["role"], "CheckBox");
    press(cx, "space");
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(cx)["label"], "Select visible packages");
    assert_eq!(focused(cx)["toggled"], "Mixed");
    press(cx, "space");
    assert_eq!(focused(cx)["toggled"], "True");
    press(cx, "space");
    assert_eq!(focused(cx)["toggled"], "False");
    let label = "Actions for com.vrchat.base";
    tab_to(cx, label);
    press(cx, "enter");
    let first = focused(cx);
    assert_eq!(first["role"], "MenuItem");
    cx.simulate_keystrokes("down");
    let second = focused(cx);
    assert_ne!(first["label"], second["label"]);
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(focused(cx), second);
    cx.simulate_keystrokes("escape");
    assert_eq!(focused(cx)["label"], label);
    view.read_with(cx, |v, _| {
        assert!(v.manage.as_ref().unwrap().row_menu.is_none())
    });
}
