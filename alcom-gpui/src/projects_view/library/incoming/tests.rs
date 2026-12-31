// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    app::{PendingArgvSlot, RootViewSlot, replay_parked_args, route_forwarded_args},
    packages::{ImportDialog, templates::WORLDS_TEMPLATE_ID},
    projects_view::tests::{drive_until, seeded_projects, test_env},
};
use alcom_core::updater::testharness::{MockResponse, MockUpdateServer};
use gpui::{
    Entity, ExternalPaths, FileDropEvent, Modifiers, TestAppContext, VisualTestContext, point, size,
};
use std::fs;
use url::Url;

fn offline() -> (AppEnv, tempfile::TempDir, crate::test_support::TestRuntime) {
    let (env, dir, runtime) = test_env();
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_official_repository(true);
        settings.set_ignore_curated_repository(true);
        settings.require_save();
        settings.save().await.unwrap();
    });
    (env, dir, runtime)
}

fn open(env: AppEnv, cx: &mut TestAppContext) -> (Entity<ProjectsView>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env);
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v
    });
    cx.simulate_resize(size(px(1120.), px(780.)));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn repo(server: &MockUpdateServer, id: &str) -> String {
    let path = format!("/{id}.json");
    let url = server.url(&path);
    let data = serde_json::json!({
        "id": format!("test.{id}"), "name":id, "url":url,
        "packages":{"dev.world.toolkit":{"versions":{"2.0.0":{
            "name":"dev.world.toolkit","version":"2.0.0","displayName":"World Toolkit"
        }}}}
    });
    server.set_route(
        &path,
        MockResponse::Body(serde_json::to_vec(&data).unwrap()),
    );
    url
}

fn entering(v: &ProjectsView, expected: &str) -> bool {
    matches!(v.packages.as_ref().and_then(|s|s.dialog()),
        Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering{url,..})) if url == expected)
}

#[gpui::test]
async fn startup_and_forwarded_links_review_one_at_a_time(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = offline();
    let http = MockUpdateServer::start();
    let first = repo(&http, "first");
    let second = repo(&http, "second");
    let (view, cx) = open(env, cx);
    let root = RootViewSlot::default();
    let parked = PendingArgvSlot::default();
    let link = format!("alcom://vpm/addRepo?url={second}&headers[]=X-Test%3Aprivate");
    cx.update(|_, cx| {
        route_forwarded_args(&root, &parked, cx, vec!["link".into(), link.clone()]);
        *root.lock().unwrap() = Some(view.downgrade());
        view.update(cx, |v, cx| {
            v.deliver_cli_args(cx, vec![format!("vcc://vpm/addRepo?url={first}")]);
        });
        replay_parked_args(&root, &parked, cx);
        route_forwarded_args(&root, &parked, cx, vec![link]);
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(entering(v, &first));
        assert_eq!(v.incoming.len(), 2);
    });
    click(cx, "close-source-dialog");
    drive_until(cx, "next link", |cx| {
        view.read_with(cx, |v, _| entering(v, &second))
    });
    assert!(http.requests().is_empty());
    view.read_with(cx, |v, _| {
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            rows,
            headers_open,
            ..
        })) = v.packages.as_ref().unwrap().dialog()
        else {
            panic!()
        };
        assert!(headers_open);
        assert_eq!(rows[0].name, "X-Test");
        assert_eq!(rows[0].value, "private");
    });
    click(cx, "submit-source");
    drive_until(cx, "package review", |cx| {
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            assert!(s.groups().custom.is_empty());
            matches!(
                s.dialog(),
                Some(PackagesDialog::AddRepository(AddRepositoryDialog::Confirming { info, .. }))
                    if info.packages.len() == 1
            )
        })
    });
    assert_eq!(http.requests()[0].header("x-test"), Some("private"));
    click(cx, "submit-source");
    drive_until(cx, "committed before next link", |cx| {
        view.read_with(cx, |v, _| {
            entering(v, &second) && v.packages.as_ref().unwrap().groups().custom.len() == 1
        })
    });
    click(cx, "submit-source");
    drive_until(cx, "duplicate", |cx| {
        view.read_with(cx, |v, _| {
            matches!(
                v.packages.as_ref().unwrap().dialog(),
                Some(PackagesDialog::AddRepository(
                    AddRepositoryDialog::Duplicated { .. }
                ))
            )
        })
    });
    click(cx, "close-source-dialog");
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert_eq!(s.groups().custom.len(), 1);
        assert!(s.groups().find("test.first").is_none());
        assert!(s.dialog().is_none());
    });
}

#[gpui::test]
async fn cancelled_repository_check_and_failed_save_can_be_retried(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = offline();
    let http = MockUpdateServer::start();
    let url = repo(&http, "retry");
    let (view, cx) = open(env.clone(), cx);
    let link = format!("alcom://vpm/addRepo?url={url}&headers[]=X-Test%3Adraft");
    view.update(cx, |v, cx| v.deliver_cli_args(cx, vec![link.clone(), link]));
    drive_until(cx, "first link", |cx| {
        view.read_with(cx, |v, _| entering(v, &url))
    });

    let held = runtime.block_on(env.settings.load_mut(&env.io)).unwrap();
    click(cx, "submit-source");
    view.read_with(cx, |v, _| {
        assert!(matches!(
            v.packages.as_ref().unwrap().dialog(),
            Some(PackagesDialog::AddRepository(
                AddRepositoryDialog::Downloading
            ))
        ))
    });
    cx.simulate_keystrokes("escape");
    drop(held);
    drive_until(cx, "second link", |cx| {
        view.read_with(cx, |v, _| entering(v, &url) && v.incoming.len() == 0)
    });

    let review = |cx: &mut VisualTestContext| {
        click(cx, "submit-source");
        drive_until(cx, "repository review", |cx| {
            view.read_with(cx, |v, _| {
                matches!(
                    v.packages.as_ref().unwrap().dialog(),
                    Some(PackagesDialog::AddRepository(
                        AddRepositoryDialog::Confirming { .. }
                    ))
                )
            })
        });
    };
    review(cx);
    http.set_route("/retry.json", MockResponse::Status(503));
    let held = runtime.block_on(env.settings.load_mut(&env.io)).unwrap();
    click(cx, "submit-source");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| {
        assert!(matches!(
            v.packages.as_ref().unwrap().dialog(),
            Some(PackagesDialog::AddRepository(AddRepositoryDialog::Adding))
        ))
    });
    drop(held);
    drive_until(cx, "failed save", |cx| {
        view.read_with(cx, |v, _| !v.packages.as_ref().unwrap().repository_busy())
    });
    view.read_with(cx, |v, _| {
        let screen = v.packages.as_ref().unwrap();
        assert!(screen.groups().custom.is_empty());
        assert!(entering(v, &url), "Failed repository save lost the URL");
        assert!(screen.sources.error.is_some());
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering { rows, .. })) =
            screen.dialog()
        else {
            unreachable!()
        };
        assert_eq!(rows[0].name, "X-Test");
        assert_eq!(rows[0].value, "draft");
    });
    assert!(cx.debug_bounds("source-review-error").is_some());
    repo(&http, "retry");
    review(cx);
    click(cx, "submit-source");
    drive_until(cx, "retry added the repository", |cx| {
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            s.dialog().is_none() && s.groups().custom.len() == 1
        })
    });
}

#[gpui::test]
async fn dropped_lists_wait_for_review_and_import_only_the_selection(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, _runtime) = offline();
    let http = MockUpdateServer::start();
    let first = repo(&http, "first");
    let second = repo(&http, "second");
    let a = dir.path().join("source A.alcomrepositories");
    let b = dir.path().join("source B.ALCOMREPOSITORIES");
    fs::write(&a, format!("\u{feff}# sources\n{first}")).unwrap();
    fs::write(
        &b,
        format!("alcom://vpm/addRepo?url={second}\ninvalid\n{first}"),
    )
    .unwrap();
    let (view, cx) = open(env, cx);
    let position = point(px(500.), px(220.));
    cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(vec![a, b, dir.path().join("missing.alcomrepositories")].into()),
    });
    cx.run_until_parked();
    cx.simulate_event(FileDropEvent::Submit { position });
    drive_until(cx, "dropped lists", |cx| {
        view.read_with(cx, |v, _| {
            v.packages
                .as_ref()
                .is_some_and(|s| s.sources.list.contains(&second))
        })
    });
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert!(s.sources.error.is_some());
        assert!(s.groups().custom.is_empty());
    });
    assert!(http.requests().is_empty());
    click(cx, "submit-source");
    drive_until(cx, "selection", |cx| {
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            assert!(s.groups().custom.is_empty());
            matches!(
                s.dialog(),
                Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages { pairs, .. }))
                    if pairs.len() == 3
            )
        })
    });
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert_eq!(s.sources.invalid, [4]);
        assert_eq!(s.sources.lines, [2, 3, 5]);
    });
    click(cx, "source-import-check-1");
    http.set_route("/first.json", MockResponse::Status(503));
    click(cx, "submit-source");
    drive_until(cx, "import failed", |cx| {
        view.read_with(cx, |v, _| !v.packages.as_ref().unwrap().repository_busy())
    });
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert!(s.groups().custom.is_empty());
        assert!(s.sources.list.contains(&second), "Import lost the list");
        assert!(s.sources.error.is_some());
        assert!(s.sources.excluded.contains(&1));
        assert!(matches!(
            s.dialog(),
            Some(PackagesDialog::Import(ImportDialog::ConfirmingList { .. }))
        ));
    });
    assert!(cx.debug_bounds("source-review-error").is_some());
    repo(&http, "first");
    click(cx, "submit-source");
    drive_until(cx, "review again", |cx| {
        view.read_with(cx, |v, _| {
            matches!(
                v.packages.as_ref().unwrap().dialog(),
                Some(PackagesDialog::Import(
                    ImportDialog::ConfirmingPackages { .. }
                ))
            )
        })
    });
    click(cx, "submit-source");
    drive_until(cx, "selection saved", |cx| {
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            s.dialog().is_none() && s.groups().find("test.first").is_some()
        })
    });
    view.read_with(cx, |v, _| {
        assert_eq!(v.packages.as_ref().unwrap().groups().custom.len(), 1)
    });
}

#[gpui::test]
async fn template_file_open_cannot_overwrite_an_edit_or_replace_without_consent(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = offline();
    let template = |name: &str| {
        serde_json::json!({
            "$type":"com.anatawa12.vrc-get.custom-template","formatVersion":"1.0",
            "id":"studio.world", "displayName":name,"base":WORLDS_TEMPLATE_ID,
            "unityVersion":"2022.3.22","vpmDependencies":{},"unityPackages":[]
        })
        .to_string()
    };
    let before = template("Original");
    let replacement = template("Replacement");
    let original = dir.path().join(
        runtime
            .block_on(alcom_core::templates::save_template_file(
                &env.io,
                "Original",
                before.as_bytes(),
            ))
            .unwrap(),
    );
    let path = dir.path().join("from disk.alcomtemplate");
    fs::write(&path, &replacement).unwrap();
    let url = Url::from_file_path(&path).unwrap().to_string();
    let (view, cx) = open(env, cx);
    view.update(cx, |v, cx| {
        v.open_resource(PackagesTab::Repositories, cx);
        v.packages.as_mut().unwrap().open_add_dialog();
        v.set_packages_add_url("https://unfinished.test", cx);
        v.deliver_cli_args(
            cx,
            vec![
                "vcc://vpm/addRepo?url=file:///invalid".into(),
                url.clone(),
                url,
            ],
        );
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(entering(v, "https://unfinished.test")));
    click(cx, "close-source-dialog");
    let deadline = Instant::now() + Duration::from_secs(10);
    while cx.debug_bounds("apply-template-import").is_none() {
        assert!(
            Instant::now() < deadline,
            "The queued template review never opened"
        );
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    view.read_with(cx, |v, _| assert!(v.native_templates_open()));
    click(cx, "apply-template-import");
    assert_eq!(fs::read_to_string(&original).unwrap(), before);
    click(cx, "incoming-template-0");
    fs::write(&path, "changed after review").unwrap();
    click(cx, "apply-template-import");
    drive_until(cx, "replacement saved", |_| {
        fs::read_to_string(&original).is_ok_and(|s| s == replacement)
    });
}
