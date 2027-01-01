// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{create_test_project, drive_until, test_env};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use std::fs;

const WORLD: &str = "com.vrchat.worlds";
const AVATAR: &str = "com.vrchat.avatars";
const SETTINGS: &str = "ProjectSettings/ProjectSettings.asset";
const MANIFEST: &str = "Packages/vpm-manifest.json";
const VERSION: &str = "ProjectSettings/ProjectVersion.txt";
const ORIGINAL: &str = "  disableOldInputManagerSupport: 1\n";
const UNITY: &str =
    "m_EditorVersion: 2019.4.31f1\nm_EditorVersionWithRevision: 2019.4.31f1 (bd5abf232a62)\n";

// Use the real project database, filesystem, resolver and ZIP writer. Only
// local test fixtures are available to the resolver.
async fn register(env: &AppEnv, root: &Path, package: &str, provide_sdk: bool) -> PathBuf {
    let path = create_test_project(root, "Windmill");
    fs::remove_file(path.join(MANIFEST)).unwrap();
    fs::write(path.join(VERSION), UNITY).unwrap();
    fs::write(path.join(SETTINGS), ORIGINAL).unwrap();
    let plugins = path.join("Assets/VRCSDK/Plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(
        plugins.join(if package == WORLD {
            "VRCSDK3.dll"
        } else {
            "VRCSDK3A.dll"
        }),
        "old SDK",
    )
    .unwrap();
    fs::write(path.join("Assets/Main.unity"), "scene").unwrap();
    let mut settings = env.settings.load_mut(&env.io).await.unwrap();
    settings.set_ignore_official_repository(true);
    settings.set_ignore_curated_repository(true);
    settings.set_project_backup_path(root.join("Backups").to_str().unwrap());
    settings.require_save();
    settings.save().await.unwrap();
    if provide_sdk {
        let sdk = root.join("SDK");
        fs::create_dir(&sdk).unwrap();
        fs::write(sdk.join("package.json"), serde_json::json!({
            "name": package, "version": "3.4.2", "url": "", "legacyFolders": {"Assets/VRCSDK": null}
        }).to_string()).unwrap();
        alcom_core::operations::packages::add_user_packages(
            &env.settings,
            &env.packages,
            &env.io,
            vec![sdk.to_str().unwrap().to_owned()],
        )
        .await
        .unwrap();
    }
    let added = add_projects_from_paths(
        &env.settings,
        &env.io,
        vec![path.to_str().unwrap().to_owned()],
    )
    .await
    .unwrap();
    assert!(matches!(added, AddProjectsOutcome::Successful));
    path
}

fn open(env: AppEnv, cx: &mut TestAppContext) -> (Entity<ProjectsView>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env);
        v.setup = None;
        v.refresh(cx);
        v
    });
    cx.simulate_resize(size(px(1120.), px(780.)));
    drive_until(cx, "library", |cx| view.read_with(cx, |v, _| !v.loading()));
    (view, cx)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn review(view: &Entity<ProjectsView>, cx: &mut VisualTestContext) {
    click(cx, "migrate-legacy");
    drive_until(cx, "destination preview", |cx| {
        view.read_with(cx, |v, _| {
        matches!(&v.dialog, Some(ProjectDialog::LegacyMigration(d)) if d.choice == ProjectBackupType::Copy && d.can_start())
    })
    });
}

fn verify_success(
    view: &Entity<ProjectsView>,
    cx: &mut TestAppContext,
    target: &Path,
    package: &str,
) {
    drive_until(cx, "open Manage", |cx| {
        view.read_with(cx, |v, _| {
            if let Some(ProjectDialog::LegacyMigration(d)) = &v.dialog
                && let Phase::Failed { message, .. } = &d.phase
            {
                panic!("{message}")
            }
            !v.loading() && v.manage.as_ref().is_some_and(|m| !m.is_loading())
        })
    });
    view.read_with(cx, |v, _| {
        assert!(v.dialog.is_none());
        let m = v.manage.as_ref().unwrap();
        assert_eq!(Path::new(&m.project_path), target);
        assert!(m.load.data().is_some(), "{:?}", m.load);
        let project = v.available_project(target.to_str().unwrap()).unwrap();
        assert_eq!(PackageAction::for_project(project), PackageAction::Manage);
    });
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join(MANIFEST)).unwrap()).unwrap();
    assert_eq!(manifest["locked"][package]["version"], "3.4.2");
    assert!(
        target
            .join("Packages")
            .join(package)
            .join("package.json")
            .is_file()
    );
    assert!(!target.join("Assets/VRCSDK").exists());
    assert_eq!(
        fs::read_to_string(target.join(SETTINGS)).unwrap(),
        "  disableOldInputManagerSupport: 0\n"
    );
    assert_eq!(fs::read_to_string(target.join(VERSION)).unwrap(), UNITY);
    assert_eq!(
        fs::read_to_string(target.join("Assets/Main.unity")).unwrap(),
        "scene"
    );
}

#[gpui::test]
async fn all_library_views_and_the_narrow_menu_can_review_without_writing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, true));
    let (view, cx) = open(env, cx);
    for layout in [LibraryView::Gallery, LibraryView::List, LibraryView::Split] {
        view.update(cx, |v, cx| {
            v.library.prefs.view = layout;
            cx.notify();
        });
        cx.run_until_parked();
        review(&view, cx);
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
    }
    cx.simulate_resize(size(px(360.), px(690.)));
    view.update(cx, |v, cx| {
        v.library.prefs.view = LibraryView::List;
        v.open_project_menu(
            source.to_str().unwrap().into(),
            Some(gpui::point(px(300.), px(300.))),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("migrate-legacy").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(matches!(v.dialog, Some(ProjectDialog::LegacyMigration(_))))
    });
    click(cx, "close-source-dialog");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none() && v.manage.is_none()));
    assert!(!source.join(MANIFEST).exists());
    assert!(!dir.path().join("Windmill-Migrated").exists());
    assert!(!dir.path().join("Backups").exists());
}

#[gpui::test]
async fn world_copy_uses_the_claimed_folder_even_if_the_preview_was_taken(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, true));
    let first = dir.path().join("Windmill-Migrated");
    fs::create_dir(&first).unwrap();
    let (view, cx) = open(env, cx);
    review(&view, cx);
    let preview = dir.path().join("Windmill-Migrated-1");
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LegacyMigration(d)) = &v.dialog else {
            panic!()
        };
        let Phase::Review { copy, .. } = &d.phase else {
            panic!()
        };
        assert_eq!(copy.as_deref(), preview.to_str());
    });
    fs::create_dir(&preview).unwrap();
    click(cx, "confirm-legacy-migration");
    verify_success(&view, cx, &dir.path().join("Windmill-Migrated-2"), WORLD);
    assert!(first.read_dir().unwrap().next().is_none());
    assert!(preview.read_dir().unwrap().next().is_none());
    assert!(!source.join(MANIFEST).exists());
    assert!(source.join("Assets/VRCSDK/Plugins/VRCSDK3.dll").is_file());
    assert_eq!(fs::read_to_string(source.join(SETTINGS)).unwrap(), ORIGINAL);
}

#[gpui::test]
async fn avatar_backup_contains_the_pre_migration_project(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), AVATAR, true));
    let (view, cx) = open(env, cx);
    review(&view, cx);
    click(cx, "migration-BackupArchive");
    click(cx, "confirm-legacy-migration");
    verify_success(&view, cx, &source, AVATAR);
    let archive = dir
        .path()
        .join("Backups")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let files = runtime.block_on(crate::manage::backup::read_zip(&archive));
    assert_eq!(files[SETTINGS].0, ORIGINAL.as_bytes());
    assert_eq!(files["Assets/VRCSDK/Plugins/VRCSDK3A.dll"].0, b"old SDK");
    assert!(!files.contains_key(MANIFEST));
}

#[gpui::test]
async fn in_place_checks_unity_at_open_and_confirmation(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, true));
    let (view, cx) = open(env.clone(), cx);
    assert!(env.unity_state.try_mark_starting(&source).is_some());
    click(cx, "migrate-legacy");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none()));
    env.unity_state.clear_launching(&source);
    review(&view, cx);
    click(cx, "migration-None");
    assert!(env.unity_state.try_mark_starting(&source).is_some());
    click(cx, "confirm-legacy-migration");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none() && v.manage.is_none()));
    assert!(!source.join(MANIFEST).exists());
    env.unity_state.clear_launching(&source);
    review(&view, cx);
    click(cx, "migration-None");
    click(cx, "confirm-legacy-migration");
    verify_success(&view, cx, &source, WORLD);
    assert!(!dir.path().join("Windmill-Migrated").exists());
    assert!(!dir.path().join("Backups").exists());
}

#[gpui::test]
async fn failed_backup_never_starts_conversion(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), AVATAR, true));
    fs::write(dir.path().join("Backups"), "not a folder").unwrap();
    let (view, cx) = open(env, cx);
    review(&view, cx);
    click(cx, "migration-BackupArchive");
    click(cx, "confirm-legacy-migration");
    drive_until(cx, "backup failure", |cx| {
        view.read_with(cx, |v, _| {
        !v.loading() && matches!(&v.dialog, Some(ProjectDialog::LegacyMigration(d)) if matches!(d.phase, Phase::Failed { target: None, .. }))
    })
    });
    click(cx, "close-source-dialog");
    view.read_with(cx, |v, _| assert!(v.dialog.is_none() && v.manage.is_none()));
    assert_eq!(fs::read_to_string(source.join(SETTINGS)).unwrap(), ORIGINAL);
    assert!(!source.join(MANIFEST).exists());
}

#[gpui::test]
async fn missing_sdk_shows_the_saved_backup_after_failure(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, false));
    let (view, cx) = open(env, cx);
    review(&view, cx);
    click(cx, "migration-BackupArchive");
    click(cx, "confirm-legacy-migration");
    drive_until(cx, "resolver failure", |cx| {
        view.read_with(cx, |v, _| {
        !v.loading() && matches!(&v.dialog, Some(ProjectDialog::LegacyMigration(d)) if matches!(d.phase, Phase::Failed { .. }))
    })
    });
    view.read_with(cx, |v, _| {
        let Some(ProjectDialog::LegacyMigration(d)) = &v.dialog else {
            panic!()
        };
        let Phase::Failed {
            message,
            target,
            archive,
        } = &d.phase
        else {
            panic!()
        };
        assert!(message.contains(WORLD), "{message}");
        assert_eq!(target.as_deref(), source.to_str());
        assert!(Path::new(archive.as_ref().unwrap()).is_file());
        assert!(v.manage.is_none());
    });
}

#[gpui::test]
async fn cancellation_and_opening_unity_during_backup_both_stop_migration(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, true));
    let (view, cx) = open(env.clone(), cx);
    review(&view, cx);
    click(cx, "migration-BackupArchive");
    view.update(cx, |v, cx| {
        v.start_legacy_migration(cx);
        v.dismiss_legacy_migration(cx);
        assert!(v.dialog.is_none());
    });
    review(&view, cx);
    assert!(!source.join(MANIFEST).exists());
    click(cx, "migration-BackupArchive");
    view.update(cx, |v, cx| {
        v.start_legacy_migration(cx);
        assert!(env.unity_state.try_mark_starting(&source).is_some());
    });
    drive_until(cx, "blocked after backup", |cx| {
        view.read_with(cx, |v, _| {
        !v.loading() && matches!(&v.dialog, Some(ProjectDialog::LegacyMigration(d))
            if matches!(&d.phase, Phase::Failed { target: None, archive: Some(zip), .. } if Path::new(zip).is_file()))
    })
    });
    assert!(!source.join(MANIFEST).exists());
    assert_eq!(fs::read_to_string(source.join(SETTINGS)).unwrap(), ORIGINAL);
}

#[gpui::test]
async fn first_migration_waits_for_an_uncached_repository(cx: &mut TestAppContext) {
    use alcom_core::updater::testharness::{MockResponse, MockUpdateServer};
    use async_zip::{Compression, ZipEntryBuilder, base::write::ZipFileWriter};
    use serde_json::json;

    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let server = MockUpdateServer::start();
    let source = runtime.block_on(register(&env, dir.path(), WORLD, false));
    let sdk = json!({
        "name": WORLD, "version": "3.4.2", "url": server.url("/sdk.zip"),
        "legacyFolders": {"Assets/VRCSDK": null}
    });
    let index = json!({
        "id":"test.legacy", "url":server.url("/repo.json"),
        "packages":{(WORLD):{"versions":{"3.4.2": sdk}}}
    });
    server.set_route(
        "/repo.json",
        MockResponse::Body(serde_json::to_vec(&index).unwrap()),
    );
    runtime.block_on(async {
        let mut zip = ZipFileWriter::new(Vec::new());
        zip.write_entry_whole(
            ZipEntryBuilder::new("package.json".into(), Compression::Stored),
            &serde_json::to_vec(&sdk).unwrap(),
        )
        .await
        .unwrap();
        server.set_route("/sdk.zip", MockResponse::Body(zip.close().await.unwrap()));
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        assert!(settings.add_remote_repo(
            &server.url("/repo.json").parse().unwrap(),
            None,
            Default::default(),
            &serde_json::from_value(index).unwrap(),
            &dir.path().join("repo.json"),
        ));
        settings.require_save();
        settings.save().await.unwrap();
    });
    let (view, cx) = open(env, cx);
    review(&view, cx);
    click(cx, "migration-None");
    click(cx, "confirm-legacy-migration");
    verify_success(&view, cx, &source, WORLD);
    assert!(server.requests().iter().any(|r| r.path() == "/sdk.zip"));
}

#[cfg(target_os = "linux")]
impl ProjectsView {
    pub(in crate::projects_view::library) fn preview_legacy_copy(&mut self) {
        let project = self
            .library_source()
            .iter()
            .find(|p| p.name() == "WindmillIsles")
            .unwrap()
            .clone();
        self.dialog = Some(ProjectDialog::LegacyMigration(LegacyMigration {
            project,
            choice: ProjectBackupType::Copy,
            phase: Phase::Review {
                copy: Some("/home/creator/Projects/WindmillIsles-Copy".into()),
                backup_dir: Some("/home/creator/Backups".into()),
            },
            task: gpui::Task::ready(()),
        }));
    }
}
