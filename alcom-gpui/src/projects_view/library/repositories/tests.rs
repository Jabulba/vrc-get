// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    packages::{
        ImportDialog, PackagesEffect, PickKind,
        repositories::HeaderRow,
        sources::{Catalog, descriptor, masked_input},
    },
    projects_view::tests::{seeded_projects, test_env},
};
use alcom_core::operations::packages::TauriRepositoriesInfo;
use alcom_core::{
    operations::packages::{TauriDownloadRepository as Download, TauriUserRepository},
    updater::testharness::{MockResponse, MockUpdateServer},
};
use gpui::{Modifiers, TestAppContext, point, size};

#[test]
fn validate_links_and_never_paint_pasted_header_values() {
    let link =
        "vcc://vpm/addRepo?url=https%3A%2F%2Fsource.test%2Fvpm.json&headers%5B%5D=X-Key%3Aprivate";
    let alcom = link.replacen("vcc:", "alcom:", 1);
    let parsed = descriptor(Language::En, link, &[]).unwrap();
    assert_eq!(
        descriptor(Language::En, &alcom, &[]).unwrap().headers,
        parsed.headers
    );
    assert!(
        !masked_input(Language::En, &format!("{alcom}\n{alcom}&headers[]=invalid"))
            .contains("private")
    );
    assert!(descriptor(Language::En, &format!("{alcom}&headers[]=X-Key:again"), &[]).is_err());
    assert_eq!(parsed.url.as_str(), "https://source.test/vpm.json");
    assert_eq!(parsed.headers.get("X-Key").unwrap().as_ref(), "private");
    assert!(!masked_input(Language::En, &format!("\n{link}\n{link} broken")).contains("private"));
    assert!(descriptor(Language::En, &format!("{link}&headers[]=X-Key:again"), &[]).is_err());
    let header = |key: &str, value: &str| HeaderRow {
        name: key.to_owned(),
        value: value.to_owned(),
    };
    assert!(descriptor(Language::En, link, &[header("x-key", "second")]).is_err());
    assert!(descriptor(Language::En, link, &[header("x", "a\r\nb")]).is_err());
    assert!(descriptor(Language::En, link, &[header("bad name", "value")]).is_err());
    for invalid in [
        "file:///etc/config",
        "https://secret@source.test/",
        "http://a.test\nhttp://b.test",
        "vcc://vpm/addRepo?url=file:///local",
    ] {
        assert!(descriptor(Language::En, invalid, &[]).is_err());
    }
}

fn settle(screen: &mut PackagesScreen) {
    let start = Instant::now();
    loop {
        for effect in screen.drain() {
            match effect {
                PackagesEffect::Thrown(err) => panic!("core failure: {err:?}"),
                PackagesEffect::Toast {
                    kind: ToastKind::Error,
                    key,
                    ..
                } => panic!("failure: {key}"),
                PackagesEffect::Pick(_) => panic!("unexpected picker"),
                _ => {}
            }
        }
        if !screen.poll_sources() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "repository operation stalled"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn native_changes_round_trip_through_vpm_and_the_picker() {
    let (env, dir, runtime) = test_env();
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_curated_repository(true);
        settings.set_ignore_official_repository(true);
        settings.require_save();
        settings.save().await.unwrap();
    });
    let http = MockUpdateServer::start();
    let repo = |key: &str| {
        let path = format!("/{key}.json");
        let data = serde_json::json!({
            "id":format!("test.{key}"),"name":key,"url":http.url(&path),
            "packages":{"dev.world.toolkit":{"versions":{"2.0.0":{
                "name":"dev.world.toolkit","version":"2.0.0","displayName":"World Toolkit"
            }}}}
        });
        http.set_route(
            &path,
            MockResponse::Body(serde_json::to_vec(&data).unwrap()),
        );
        http.url(&path)
    };
    let first = repo("first");
    let second = repo("second");
    let third = repo("third");
    let mut screen = PackagesScreen::new(env);
    settle(&mut screen);
    assert!(screen.groups().builtin.is_empty());
    screen.open_add_dialog();
    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
        url, rows, ..
    })) = screen.dialog_mut()
    {
        *url = first.clone();
        rows[0] = HeaderRow {
            name: "X-Test".into(),
            value: "secret-value".into(),
        };
    }
    screen.review_repository();
    settle(&mut screen);
    assert!(
        matches!(screen.dialog(),Some(PackagesDialog::AddRepository(AddRepositoryDialog::Confirming{info,..})) if info.packages.len()==1)
    );
    assert!(
        screen.groups().custom.is_empty(),
        "review must not add the source"
    );
    assert_eq!(http.requests()[0].header("x-test"), Some("secret-value"));
    screen.edit_repository();
    screen.review_repository();
    settle(&mut screen);
    screen.confirm_add_from_info();
    settle(&mut screen);
    screen.set_search("wOrLd ToOlKiT".into());
    let groups = screen.groups();
    assert_eq!(groups.counts, [1, 1, 0]);
    assert_eq!(groups.custom[0].packages.unwrap()[0].version.major, 2);
    assert_eq!(groups.custom[0].headers, ["X-Test"]);
    screen.set_search(String::new());
    screen.toggle_visibility("test.first".into(), false);
    settle(&mut screen);
    assert_eq!(screen.groups().counts, [1, 0, 1]);
    screen.sources.filter = SourceFilter::Visible;
    assert!(screen.groups().custom.is_empty());
    screen.toggle_visibility("test.first".into(), true);
    settle(&mut screen);
    assert_eq!(screen.groups().custom.len(), 1);

    let path = dir.path().join("list.alcomrepositories");
    std::fs::write(
        &path,
        format!("# comment\n{second}\n{first}\n\nbad\n{third}\n{second}"),
    )
    .unwrap();
    screen.enter_list(String::new());
    screen.picked(PickKind::ImportRepositories, vec![path.clone()]);
    settle(&mut screen);
    screen.review_list();
    settle(&mut screen);
    assert_eq!(screen.sources.lines, [2, 3, 6, 7]);
    assert_eq!(screen.sources.invalid, [5]);
    let Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages { pairs, .. })) =
        screen.dialog()
    else {
        panic!("expected the review")
    };
    assert!(matches!(pairs[0].1, Download::Success { .. }));
    assert!(matches!(pairs[1].1, Download::Duplicated { .. }));
    assert!(matches!(pairs[3].1, Download::Duplicated { .. }));
    screen.sources.excluded.insert(2);
    screen.confirm_import_packages();
    settle(&mut screen);
    assert_eq!(screen.groups().custom.len(), 2);
    assert_eq!(screen.sources.expanded.as_deref(), Some("test.second"));
    assert!(screen.groups().find("test.third").is_none());
    screen.move_relative("test.second", false);
    settle(&mut screen);
    assert_eq!(screen.groups().custom[0].id, "test.second");
    screen.refresh_sources();
    settle(&mut screen);
    let preview = screen.export_preview();
    assert!(preview.starts_with(&format!("{second}\n")));
    assert!(!preview.contains("secret-value"));
    assert!(preview.contains("REDACTED"));
    for include in [false, true] {
        screen.sources.include_headers = include;
        screen.request_export();
        let Some(PackagesEffect::Pick(kind)) = screen.drain().pop() else {
            panic!("no file picker")
        };
        screen.picked(kind, vec![path.clone()]);
        settle(&mut screen);
        let saved = std::fs::read_to_string(&path).unwrap();
        let parsed = descriptor(Language::En, saved.lines().nth(1).unwrap(), &[]).unwrap();
        assert_eq!(
            parsed.headers.get("X-Test").unwrap().as_ref(),
            if include { "secret-value" } else { "REDACTED" }
        );
        assert!(!screen.sources.include_headers);
    }
    screen.open_remove_repo("second".into(), 0, "test.second".into());
    screen.confirm_remove_repo();
    settle(&mut screen);
    assert_eq!(screen.groups().custom.len(), 1);
    assert_eq!(screen.groups().custom[0].id, "test.first");
}
pub(in crate::projects_view::library) fn repository_view(env: AppEnv) -> ProjectsView {
    let mut view = ProjectsView::new(env.clone());
    view.setup = None;
    view.state = ProjectListState::Loaded(seeded_projects());
    let mut screen = PackagesScreen::new(env);
    let info = TauriRepositoriesInfo {
        user_repositories: ["tools", "shaders"]
            .into_iter()
            .enumerate()
            .map(|(index, id)| TauriUserRepository {
                index,
                id: id.into(),
                display_name: id.into(),
                url: Some(format!("https://{id}.test/vpm.json")),
            })
            .collect(),
        hidden_user_repositories: vec!["shaders".into()],
        hide_local_user_packages: false,
        show_prerelease_packages: false,
        use_official_repository: true,
        use_curated_repository: true,
    };
    screen.seed_sources(info, Catalog::default());
    view.packages = Some(screen);
    view
}

#[gpui::test]
async fn search_filters_details_and_repository_actions(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| repository_view(env));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    cx.simulate_click(point(px(482.), px(470.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.packages.as_ref().unwrap().sources.expanded.as_deref(),
            Some("tools")
        )
    });
    cx.simulate_click(point(px(1374.), px(470.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.packages
                .as_ref()
                .unwrap()
                .sources
                .menu
                .as_ref()
                .unwrap()
                .id,
            "tools"
        )
    });
    cx.simulate_click(point(px(1240.), px(679.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let dialog = v.packages.as_ref().unwrap().dialog();
        assert!(
            matches!(dialog,Some(PackagesDialog::RemoveRepo(d)) if d.id=="tools" && d.index==0)
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(881.), px(113.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let groups = v.packages.as_ref().unwrap().groups();
        assert_eq!(groups.counts, [4, 3, 1]);
        assert_eq!(groups.custom.len(), 1);
        assert_eq!(groups.custom[0].id, "shaders");
    });
    cx.simulate_click(point(px(375.), px(110.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("sha");
    cx.simulate_input("der");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let screen = v.packages.as_ref().unwrap();
        assert_eq!(screen.search(), "shader");
        assert_eq!(screen.groups().counts, [1, 0, 1]);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(1196.), px(51.)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.packages.as_ref().unwrap().sources.export)
    });
    cx.simulate_click(point(px(889.), px(615.)), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("https://tools.test/vpm.json\nhttps://shaders.test/vpm.json")
        );
    });
}

#[gpui::test]
async fn dialog_keyboard_focus_and_multiline_paste(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| repository_view(env));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    cx.simulate_click(point(px(1300.), px(55.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("https://");
    cx.simulate_input("example.test");
    cx.run_until_parked();
    let toggle = cx.debug_bounds("headers-toggle");
    cx.simulate_click(
        toggle
            .map(|b| b.center())
            .unwrap_or(point(px(599.), px(466.))),
        Modifiers::default(),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.simulate_input("X-Test");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.simulate_input("test🌙");
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            url,
            headers_open,
            rows,
        })) = v.packages.as_ref().unwrap().dialog()
        else {
            panic!("no form")
        };
        assert!(*headers_open);
        assert_eq!(url, "https://example.test");
        assert_eq!(rows[0].name, "X-Test");
        assert_eq!(rows[0].value, "test");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_click(point(px(1082.), px(52.)), Modifiers::default());
    cx.run_until_parked();
    let text = "https://one.test/\nhttps://two.test/";
    cx.update(|_, app| app.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned())));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.packages.as_ref().unwrap().sources.list, text)
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let s = v.packages.as_ref().unwrap();
        assert!(s.dialog().is_none());
        assert!(s.sources.list.is_empty());
        assert!(s.header_fhs.is_empty());
    });
}
#[gpui::test]
async fn drag_and_keyboard_reorder_the_vpm_sources(cx: &mut TestAppContext) {
    use crate::projects_view::tests::drive_until;
    use alcom_core::operations::packages::import_add_repositories;
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let http = MockUpdateServer::start();
    let inputs = ["one", "two"].map(|name| {
        let path = format!("/{name}.json");
        let data = serde_json::json!({"name":name,"id":name,"packages":{}});
        http.set_route(
            &path,
            MockResponse::Body(serde_json::to_vec(&data).unwrap()),
        );
        descriptor(Language::En, &http.url(&path), &[]).unwrap()
    });
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_curated_repository(true);
        settings.set_ignore_official_repository(true);
        settings.require_save();
        settings.save().await.unwrap();
        import_add_repositories(
            &env.settings,
            &env.packages,
            &env.http,
            &env.io,
            inputs.into(),
        )
        .await
        .unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut view = ProjectsView::new(env.clone());
        view.setup = None;
        view.state = ProjectListState::Loaded(seeded_projects());
        view.packages = Some(PackagesScreen::new(env.clone()));
        view
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    let first = |cx: &mut TestAppContext, wanted: &str| {
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            !s.repository_busy()
                && !s.catalog_loading()
                && s.groups().custom.first().is_some_and(|r| r.id == wanted)
        })
    };
    drive_until(cx, "initial sources", |cx| first(cx, "one"));
    // The actions menu uses arrows for navigation. Only the grip moves rows directly.
    let row = point(px(446.), px(239.));
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down down down");
    cx.run_until_parked();
    assert!(
        first(cx, "one"),
        "navigating the menu changed the repository order"
    );
    // The first row can't move up. Skip that disabled entry in both directions.
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    let window = cx.update(|window, _| window.window_handle());
    crate::widgets::test_support::simulate_key_press(window, "enter", cx);
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "one");
    assert!(first(cx, "one"));

    let from = point(px(290.), px(239.));
    let to = point(px(446.), px(324.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(px(304.), px(259.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    cx.update(|_, app| assert!(app.has_active_drag(), "grip didn't drag"));
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    drive_until(cx, "drag to second", |cx| first(cx, "two"));
    cx.simulate_click(from, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    drive_until(cx, "keyboard move down", |cx| first(cx, "one"));
}

fn package_catalog() -> Vec<TauriBasePackageInfo> {
    (0..1_000)
        .map(|i| TauriBasePackageInfo {
            name: format!("dev.tools.{i}"),
            display_name: Some(format!("Tool {i}")),
            description: None,
            keywords: vec![],
            version: alcom_core::dto::TauriVersion {
                major: 1,
                minor: 0,
                patch: 0,
                pre: String::new(),
                build: String::new(),
            },
            unity: None,
            changelog_url: None,
            documentation_url: None,
            vpm_dependencies: vec![],
            legacy_packages: vec![],
            is_yanked: false,
        })
        .collect()
}

#[gpui::test]
async fn expanded_repository_scrolls_the_full_catalog_without_building_offscreen_rows(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut view = repository_view(env);
        view.packages
            .as_mut()
            .unwrap()
            .sources
            .catalog
            .packages
            .insert("https://tools.test/vpm.json".into(), package_catalog());
        view
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    cx.simulate_click(point(px(482.), px(470.)), Modifiers::default());
    cx.run_until_parked();
    for (width, compact, first_height, next_height) in [
        (1440., true, 40., 40.),
        (480., true, 56., 56.),
        (1440., false, 48., 49.),
    ] {
        view.update(cx, |v, cx| {
            v.theme_state.set_compact(compact);
            cx.notify();
        });
        cx.simulate_resize(size(px(width), px(900.)));
        cx.run_until_parked();
        let first = cx.debug_bounds("source-package-0").unwrap();
        let second = cx.debug_bounds("source-package-1").unwrap();
        assert_eq!(first.size.height, px(first_height));
        assert_eq!(first.bottom(), second.top());
        assert_eq!(second.size.height, px(next_height));
        assert!(cx.debug_bounds("source-package-999").is_none());
    }
    let first = cx.debug_bounds("source-package-0").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: first.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("source-package-999").unwrap();
    assert!(last.top() > px(0.) && last.bottom() <= px(900.));
    assert!(cx.debug_bounds("source-package-0").is_none());
    cx.simulate_click(point(px(375.), px(110.)), Modifiers::default());
    cx.simulate_input("dev.tools.999");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.packages.as_ref().unwrap().groups().counts, [1, 1, 0])
    });
}

#[gpui::test]
async fn repository_reviews_scroll_large_package_lists_above_fixed_actions(
    cx: &mut TestAppContext,
) {
    use alcom_core::operations::packages::TauriRemoteRepositoryInfo;

    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| repository_view(env));
    cx.simulate_resize(size(px(910.), px(600.)));
    for import in [false, true] {
        view.update(cx, |v, cx| {
            let screen = v.packages.as_mut().unwrap();
            let info = TauriRemoteRepositoryInfo {
                display_name: "Preview".into(),
                id: "dev.preview".into(),
                url: "https://preview.test/vpm.json".into(),
                packages: package_catalog(),
            };
            screen.open_add_dialog();
            *screen.dialog_mut().unwrap() = if import {
                PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                    pairs: vec![(
                        descriptor(Language::En, &info.url, &[]).unwrap(),
                        Download::Success { value: info },
                    )],
                    open: Some(0),
                })
            } else {
                PackagesDialog::AddRepository(AddRepositoryDialog::Confirming {
                    url: info.url.clone(),
                    info,
                    headers: Default::default(),
                })
            };
            cx.notify();
        });
        cx.run_until_parked();
        let first = cx.debug_bounds("source-package-0").unwrap();
        let submit = cx.debug_bounds("submit-source").unwrap();
        assert_eq!(first.size.height, px(56.));
        assert!(cx.debug_bounds("source-package-999").is_none());
        cx.simulate_event(gpui::ScrollEvent {
            position: first.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
            ..Default::default()
        });
        cx.run_until_parked();
        let last = cx.debug_bounds("source-package-999").unwrap();
        assert!(last.top() > px(0.) && last.bottom() <= submit.top());
        assert!(cx.debug_bounds("source-package-0").is_none());
        assert_eq!(cx.debug_bounds("submit-source").unwrap(), submit);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}
