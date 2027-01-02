// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::projects_view::tests::{create_test_project, drive_until, seeded_projects, test_env};
use alcom_core::state::GuiConfigState;
use gpui::{Modifiers, MouseButton, TestAppContext, point, size};

fn library_view(env: AppEnv) -> ProjectsView {
    let mut view = ProjectsView::new(env);
    view.setup = None;
    view.state = ProjectListState::Loaded(seeded_projects());
    view.theme_state.set_mode(ThemeMode::Dark);
    view
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn closing_alcom_resumes_the_library_with_current_preferences(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, _runtime) = test_env();
    let (active, changes) = tokio::sync::watch::channel(true);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = library_view(env);
        view.watch_profile(changes, cx);
        view
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-busy").is_some());
    assert!(
        cx.debug_bounds("project-/home/tester/Projects/AvatarWorld")
            .is_none()
    );
    std::fs::write(
        dir.path().join("vrc-get/gui-config.json"),
        r#"{"theme":"light","language":"de","guiCompact":true}"#,
    )
    .unwrap();
    active.send(false).unwrap();
    drive_until(cx, "GPUI resumed", |cx| {
        view.read_with(cx, |v, _| !v.profile_paused && v.refresh_task.is_none())
    });
    assert!(cx.debug_bounds("profile-busy").is_none());
    view.read_with(cx, |v, _| {
        assert_eq!(v.theme_mode(), ThemeMode::Light);
        assert!(v.theme_state.compact());
        assert_eq!(v.language, Language::De);
    });

    active.send(true).unwrap();
    cx.run_until_parked();
    assert!(cx.debug_bounds("profile-busy").is_some());
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn library_updates_modification_times_while_open(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let clock = cx.executor().scheduler_executor().scheduler().clock();
    let (view, cx) = cx.add_window_view(|_, _| library_view(env));
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.run_until_parked();

    // A project added several minutes after the window opened is new.
    cx.executor().advance_clock(Duration::from_secs(240));
    let mut data = serde_json::to_value(seeded_projects()).unwrap();
    let added = clock.utc_now().duration_since(UNIX_EPOCH).unwrap();
    data["projects"][0]["last_modified"] = (added.as_millis() as i64).into();
    view.update(cx, |view, cx| {
        view.state = ProjectListState::Loaded(serde_json::from_value(data).unwrap());
        view.library.invalidate_order();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("metadata-Moments ago").is_some());

    cx.executor().advance_clock(Duration::from_secs(120));
    cx.run_until_parked();
    assert!(cx.debug_bounds("metadata-2 min ago").is_some());
}

#[test]
fn filters_and_selection_use_identity_not_display_name() {
    let (env, _dir, _runtime) = test_env();
    let mut view = library_view(env);
    assert!(view.library_open());
    let selected = "/home/tester/Projects/AvatarWorld";
    view.library.select(selected.into());
    let current = |view: &ProjectsView| {
        view.current_project(&view.library_order())
            .map(|p| p.path().to_owned())
    };
    assert_eq!(current(&view).as_deref(), Some(selected));
    view.library.favorites = true;
    assert_eq!(
        current(&view).as_deref(),
        Some("/home/tester/Projects/MyWorld")
    );
    view.library.favorites = false;
    assert_eq!(current(&view).as_deref(), Some(selected));
    view.library.filter = Filter::Worlds;
    view.search_query = "cool".into();
    assert_eq!(view.library_projects().len(), 1);
    view.search_query = "avatar".into();
    assert!(view.library_projects().is_empty());
    view.library.filter = Filter::Avatars;
    view.language = Language::Ja;
    for text in [
        "AVATAR",
        "2022.3.62",
        "/tester/projects/",
        view.language.ui("common.avatar"),
    ] {
        view.search_query = text.into();
        assert_eq!(current(&view).as_deref(), Some(selected));
    }
}

#[gpui::test]
async fn gallery_click_keyboard_selection_and_context_menu(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| library_view(env.clone()));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let pos = point(px(360.), px(235.));
    cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.library.prefs.view, LibraryView::Gallery);
        assert_eq!(
            v.open_menu.as_ref().unwrap().0,
            v.library_projects()[0].path()
        );
    });
    cx.simulate_click(point(px(650.), px(56.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(pos, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.library.prefs.view, LibraryView::Split);
        assert_eq!(
            v.library.selected.as_deref(),
            Some(v.library_projects()[0].path())
        );
    });
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.library.selected.as_deref(),
            Some(v.library_projects()[1].path())
        )
    });
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.library.selected.as_deref(),
            Some(v.library_projects()[2].path())
        )
    });
}

#[cfg(debug_assertions)]
fn long_library(env: AppEnv, layout: LibraryView) -> ProjectsView {
    let mut view = library_view(env);
    let mut data = serde_json::to_value(seeded_projects()).unwrap();
    let sample = data["projects"][0].clone();
    data["projects"] = (0..101)
        .rev()
        .map(|i| {
            let mut project = sample.clone();
            project["path"] = format!("/projects/{i}").into();
            project["last_modified"] = (1_781_481_600_000i64 - i).into();
            project
        })
        .collect();
    view.state = ProjectListState::Loaded(serde_json::from_value(data).unwrap());
    view.library.prefs.view = layout;
    view
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn large_library_scrolls_to_the_last_project_without_mounting_every_row(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    for (layout, width, horizontal) in [
        (LibraryView::Gallery, 1280., false),
        (LibraryView::List, 1280., false),
        (LibraryView::Split, 1280., false),
        (LibraryView::Split, 500., true),
    ] {
        let (view, cx) = cx.add_window_view(|_, _| long_library(env.clone(), layout));
        cx.simulate_resize(size(px(width), px(800.)));
        cx.run_until_parked();
        let first = cx.debug_bounds("project-/projects/0").unwrap();
        view.read_with(cx, |v, _| {
            let paths = v.unity_poll_paths();
            assert!(paths.iter().any(|p| p == "/projects/0"));
            assert!(!paths.iter().any(|p| p == "/projects/100"));
        });
        assert!(
            cx.debug_bounds("project-/projects/100").is_none(),
            "{layout:?} at {width}"
        );
        cx.simulate_event(gpui::ScrollEvent {
            position: first.center(),
            delta: gpui::ScrollDelta::Pixels(if horizontal {
                point(px(-100_000.), px(0.))
            } else {
                point(px(0.), px(-100_000.))
            }),
            ..Default::default()
        });
        cx.run_until_parked();
        let last = cx
            .debug_bounds("project-/projects/100")
            .unwrap_or_else(|| panic!("{layout:?} at {width}"));
        assert!(last.right() <= px(width) && last.bottom() <= px(800.));
        assert!(cx.debug_bounds("project-/projects/50").is_none());
        view.read_with(cx, |v, _| {
            let paths = v.unity_poll_paths();
            assert!(!paths.iter().any(|p| p == "/projects/50"));
            if layout != LibraryView::Split {
                assert!(paths.iter().any(|p| p == "/projects/100"));
            }
        });
        cx.simulate_mouse_down(last.center(), MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(last.center(), MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert_eq!(v.open_menu.as_ref().unwrap().0, "/projects/100")
        });
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn scrolling_past_a_custom_cover_does_not_pin_it_in_the_app_cache(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, _runtime) = test_env();
    let cover = dir.path().join("cover.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([100, 200, 90, 255]))
        .save(&cover)
        .unwrap();
    let (_, cx) = cx.add_window_view(|_, _| {
        let mut v = long_library(env, LibraryView::List);
        v.library
            .prefs
            .covers
            .insert("/projects/2".into(), cover.to_string_lossy().into_owned());
        v
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.run_until_parked();
    let position = cx.debug_bounds("project-/projects/2").unwrap().center();
    cx.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-/projects/2").is_none());
    cx.update(|_, cx| assert!(!gpui::ImageSource::from(cover).is_asset_cached(cx)));
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn split_reveals_keyboard_selection_and_resets_scroll_for_search(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    for width in [1280., 500.] {
        let (view, cx) = cx.add_window_view(|_, _| {
            let mut v = long_library(env.clone(), LibraryView::Split);
            v.theme_state.set_compact(true);
            v
        });
        cx.simulate_resize(size(px(width), px(720.)));
        cx.simulate_scale_factor_change(1.5);
        cx.run_until_parked();
        let first = cx.debug_bounds("project-/projects/0").unwrap();
        cx.simulate_click(first.center(), Modifiers::default());
        for (key, id) in [
            ("end", "project-/projects/100"),
            ("home", "project-/projects/0"),
            ("end", "project-/projects/100"),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            let row = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("{key} at {width}"));
            assert!(row.left() >= first.left() && row.top() >= first.top());
            assert!(row.right() <= px(width) && row.bottom() <= px(720.));
        }
        // Switching between the sidebar and the horizontal picker keeps the
        // selected project in view even when it is far from the first row.
        let resized = if width > 800. { 500. } else { 1280. };
        cx.simulate_resize(size(px(resized), px(720.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("project-/projects/100").is_some());
        cx.simulate_resize(size(px(width), px(720.)));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.set_search_query("/projects/42", cx));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("project-/projects/42").unwrap().origin,
            first.origin
        );
    }
}

#[gpui::test]
async fn picker_validates_and_persists_a_local_cover(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let path = "/home/tester/Projects/MyWorld";
    let image = dir.path().join("cover.png");
    image::RgbaImage::from_pixel(8, 5, image::Rgba([213, 124, 6, 255]))
        .save(&image)
        .unwrap();
    let invalid = dir.path().join("bad.png");
    std::fs::write(&invalid, b"not an image").unwrap();
    let view = cx.new(|_| library_view(env.clone()));
    view.update(cx, |v, cx| {
        v.edit_library_preferences(cx, |prefs| {
            prefs.collapsed = true;
            prefs.hide_covers = true;
        });
        v.set_layout(LibraryView::List, cx);
    });
    drive_until(cx, "the list preference", |_| {
        env.config
            .get()
            .gpui
            .project_library
            .as_ref()
            .is_some_and(|p| p.view == LibraryView::List)
    });
    for choice in [Some(image.clone()), None, Some(invalid)] {
        view.update(cx, |v, cx| v.pick_cover(path.into(), cx));
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories && !options.multiple);
            choice.map(|p| vec![p])
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert_eq!(v.library.prefs.covers[path], image.to_str().unwrap())
        });
    }
    drive_until(cx, "the validated cover", |_| {
        env.config
            .get()
            .gpui
            .project_library
            .as_ref()
            .is_some_and(|p| p.covers.contains_key(path))
    });
    let reloaded = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    let config = reloaded.get();
    let saved = config.gpui.project_library.as_ref().unwrap();
    assert!(saved.collapsed && !saved.hide_covers);
    assert_eq!(saved.view, LibraryView::List);
    assert_eq!(config.project_view_mode, "List");
    assert_eq!(saved.covers[path], image.to_str().unwrap());
    view.update(cx, |v, cx| v.set_cover(path.into(), None, cx));
    drive_until(cx, "removing the cover", |_| {
        env.config
            .get()
            .gpui
            .project_library
            .as_ref()
            .unwrap()
            .covers
            .is_empty()
    });
    assert!(
        image.exists(),
        "removing a cover must leave the original in place"
    );
}

#[test]
fn split_summary_reads_local_data_without_loading_repositories() {
    let (env, dir, runtime) = test_env();
    let project = create_test_project(dir.path(), "LocalProject");
    let path = project.to_string_lossy().into_owned();
    runtime
        .block_on(add_projects_from_paths(
            &env.settings,
            &env.io,
            vec![path.clone()],
        ))
        .unwrap();
    let result = runtime.block_on(details::Details::load(env.clone(), path));
    assert_eq!(result.installed, Some(0));
    assert_eq!(result.updates, None);
    assert!(env.packages.get().is_none());
    assert_eq!(result.arguments_label(Language::En), "Unity defaults");
    assert_eq!(
        result.arguments_label(Language::Ja),
        Language::Ja.ui("common.unity_defaults")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn missing_image_falls_back_to_the_same_initials_as_an_unset_cover() {
    use crate::widgets::test_support::capture_widget;
    let (env, dir, _runtime) = test_env();
    let render = |missing| {
        capture_widget(
            |_, cx| {
                cx.new(|_| {
                    let mut view = library_view(env.clone());
                    if missing {
                        let path = view.library_projects()[0].path().to_owned();
                        view.library.prefs.covers.insert(
                            path,
                            dir.path()
                                .join("missing.png")
                                .to_string_lossy()
                                .into_owned(),
                        );
                    }
                    view
                })
            },
            size(px(1440.), px(530.)),
        )
    };
    let fallback = render(false);
    let missing = render(true);
    let mut letters = 0;
    for y in 210..275 {
        for x in 400..495 {
            let pixel = fallback.get_pixel(x, y);
            assert_eq!(missing.get_pixel(x, y), pixel);
            if pixel.0[..3].iter().all(|c| *c > 240) {
                letters += 1;
            }
        }
    }
    assert!(letters > 80, "the monogram must be visible");
}
#[gpui::test]
async fn display_panel_reflows_and_drawer_preserves_desktop_preferences(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, _runtime) = test_env();
    let (view, cx) = cx.add_window_view(|_, _| library_view(env.clone()));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, x, y| {
        cx.simulate_click(point(px(x), px(y)), Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, 1386., 116.);
    view.read_with(cx, |v, _| {
        assert!(matches!(v.library.menu, Some(Panel::Display(_))))
    });
    click(cx, 1340., 237.);
    view.read_with(cx, |v, _| assert!(v.theme_state.compact()));
    click(cx, 1380., 242.);
    view.read_with(cx, |v, _| {
        assert!(v.library.prefs.hide_covers);
        assert!(v.theme_state.compact());
        assert!(matches!(v.library.menu, Some(Panel::Display(_))));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.library.menu.is_none()));
    click(cx, 196., 37.);
    view.read_with(cx, |v, _| assert!(v.library.prefs.collapsed));
    cx.simulate_resize(size(px(620.), px(800.)));
    cx.run_until_parked();
    click(cx, 31., 27.);
    view.read_with(cx, |v, _| {
        assert!(matches!(v.library.menu, Some(Panel::Drawer(_))))
    });
    click(cx, 83., 132.);
    view.read_with(cx, |v, _| {
        assert!(v.library.menu.is_none());
        assert!(v.library.favorites);
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.library.prefs.collapsed);
        assert!(v.library.prefs.hide_covers);
        assert!(v.theme_state.compact());
    });
}
#[gpui::test]
async fn independent_library_edits_preserve_other_projects_and_layout(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let load = || runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    let mut other = env.clone();
    other.config = std::sync::Arc::new(load());
    let first = cx.new(|_| library_view(env.clone()));
    let (second, cx) = cx.add_window_view(|_, _| library_view(other));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let flush = |view: &gpui::Entity<ProjectsView>, cx: &mut TestAppContext| {
        let done = view.update(cx, |v, _| v.preference_write.take().unwrap());
        runtime.block_on(done).unwrap();
        load().get().gpui.project_library.clone().unwrap()
    };

    first.update(cx, |v, cx| {
        v.set_cover("a".into(), Some("a.png".into()), cx)
    });
    flush(&first, cx);
    second.update(cx, |v, cx| v.set_layout(LibraryView::Split, cx));
    assert_eq!(flush(&second, cx).covers["a"], "a.png");
    cx.simulate_click(point(px(1386.), px(116.)), Modifiers::default());
    cx.run_until_parked();
    let reset = cx.debug_bounds("reset-display").unwrap().center();
    cx.simulate_click(reset, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(flush(&second, cx).covers["a"], "a.png");
    second.update(cx, |v, cx| {
        v.set_cover("b".into(), Some("b.png".into()), cx)
    });
    flush(&second, cx);
    first.update(cx, |v, cx| v.set_cover("a".into(), None, cx));
    let saved = flush(&first, cx);
    assert_eq!(saved.view, LibraryView::Split);
    assert!(!saved.covers.contains_key("a"));
    assert_eq!(saved.covers["b"], "b.png");
}

#[gpui::test]
async fn rapid_preference_writes_preserve_other_fields_and_the_latest_choice(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, _dir, runtime) = test_env();
    let view = cx.new(|_| library_view(env.clone()));
    let completed = view.update(cx, |v, cx| {
        for mode in [
            LibraryView::List,
            LibraryView::Split,
            LibraryView::Gallery,
            LibraryView::List,
        ] {
            v.set_layout(mode, cx);
            v.set_sorting_key(SortingKey::Name, cx);
        }
        v.apply_library_theme(ThemeMode::Light, cx);
        v.edit_library_preferences(cx, |prefs| prefs.accent = LibraryAccent::Lilac);
        v.edit_library_preferences(cx, |prefs| prefs.collapsed = true);
        v.set_layout(LibraryView::Split, cx);
        v.preference_write.take().unwrap()
    });
    runtime.block_on(completed).unwrap();
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    let saved = config.get();
    view.read_with(cx, |v, _| {
        assert_eq!(saved.gpui.project_library.as_ref(), Some(&v.library.prefs));
        assert_eq!(saved.project_sorting, v.sorting());
        assert_eq!(saved.theme, ThemeMode::Light.as_str());
        assert_eq!(saved.project_view_mode, "List");
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
async fn remembers_the_chosen_editor_across_launches_until_forgotten(cx: &mut TestAppContext) {
    use alcom_core::operations::{
        projects::add_projects_from_paths, settings::add_unity_installation,
    };
    use std::os::unix::fs::PermissionsExt;
    use vrc_get_vpm::version::UnityVersion;

    cx.executor().allow_parking();
    let (env, dir, rt) = test_env();
    let project = create_test_project(dir.path(), "Project with spaces");
    let path = project.to_str().unwrap().to_owned();
    let version = "2022.3.6f1";
    let log = dir.path().join("launches");
    rt.block_on(async {
        let mut cfg = env.config.load_mut().await.unwrap();
        cfg.libxml2_missing_action = alcom_core::config::Libxml2MissingAction::Ignore;
        cfg.save().await.unwrap();
        add_projects_from_paths(&env.settings, &env.io, vec![path.clone()])
            .await
            .unwrap();

        // Two executables with the same version. Each records which one ran.
        for name in ["Unity one", r#"Unity "two""#] {
            let editor = dir.path().join(name);
            std::fs::write(
                &editor,
                "#!/bin/sh\nprintf '%s\\n' \"$0\" >> \"$(dirname \"$0\")/launches\"\n",
            )
            .unwrap();
            std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();
            add_unity_installation(
                &env.io,
                editor.to_str().unwrap(),
                UnityVersion::parse(version).unwrap(),
            )
            .await
            .unwrap();
        }
    });

    let launch = |v: &mut ProjectsView, cx: &mut Context<ProjectsView>| {
        v.open_unity_clicked(path.clone(), Some(version.to_owned()), None, cx)
    };
    let (view, cx) = cx.add_window_view(|_, _| library_view(env.clone()));
    view.update(cx, launch);
    drive_until(cx, "editor picker", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.dialog, Some(ProjectDialog::UnitySelector(_)))
        })
    });
    let chosen = view.read_with(cx, |v, _| {
        let Some(ProjectDialog::UnitySelector(d)) = &v.dialog else {
            unreachable!()
        };
        d.installations[1].path.clone()
    });
    for id in ["editor-1", "remember-editor", "open-editor"] {
        let pos = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_click(pos, Modifiers::default());
        cx.run_until_parked();
    }
    let launches = || std::fs::read_to_string(&log).unwrap_or_default();
    let saved = || rt.block_on(get_unity_path(&env.io, path.clone())).unwrap();
    drive_until(cx, "launch and save", |_| {
        !launches().is_empty() && saved().is_some()
    });
    assert_eq!(saved().as_deref(), Some(chosen.as_str()));

    // The editor exited without locking the project, as it can after a license error.
    let can_retry = || {
        unity::unity_status_info(&env.unity_state, &project).kind == unity::UnityStatusKind::Closed
    };
    drive_until(cx, "retry after the editor exited", |_| can_retry());

    // A fresh view must launch the same editor without opening the picker.
    let reopened = cx.new(|_| library_view(env.clone()));
    reopened.update(cx, launch);
    drive_until(cx, "second launch", |cx| {
        launches().lines().count() == 2 || reopened.read_with(cx, |v, _| v.dialog.is_some())
    });
    assert!(reopened.read_with(cx, |v, _| v.dialog.is_none()));
    assert_eq!(
        launches().lines().collect::<Vec<_>>(),
        [chosen.as_str(), chosen.as_str()]
    );

    drive_until(cx, "editor exited again", |_| can_retry());
    reopened.update(cx, |v, cx| v.forget_library_editor(path.clone(), cx));
    drive_until(cx, "forget editor", |_| saved().is_none());
    let after_forget = cx.new(|_| library_view(env.clone()));
    after_forget.update(cx, launch);
    drive_until(cx, "picker after forget", |cx| {
        after_forget.read_with(cx, |v, _| {
            matches!(v.dialog, Some(ProjectDialog::UnitySelector(_)))
        })
    });
    assert_eq!(launches().lines().count(), 2);
}

#[gpui::test]
async fn project_root_cover_is_discovered_overridden_reloaded_and_cleared(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let project = create_test_project(dir.path(), "CoverProject");
    let path = project.to_string_lossy().into_owned();
    let root_cover = project.join("Cover.PNG");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 120, 220, 255]))
        .save(&root_cover)
        .unwrap();
    let manual_cover = dir.path().join("custom.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([220, 80, 40, 255]))
        .save(&manual_cover)
        .unwrap();
    runtime
        .block_on(add_projects_from_paths(
            &env.settings,
            &env.io,
            vec![path.clone()],
        ))
        .unwrap();

    let view = cx.new(|_| {
        let mut view = ProjectsView::new(env.clone());
        view.setup = None;
        view
    });
    let refresh_and_wait = |cx: &mut TestAppContext| {
        view.update(cx, |v, cx| v.refresh(cx));
        drive_until(cx, "project refresh", |cx| {
            view.read_with(cx, |v, _| {
                v.refresh_task.is_none() && matches!(v.state, ProjectListState::Loaded(_))
            })
        });
    };
    let menu_labels = |cx: &mut TestAppContext| -> Vec<String> {
        let weak = view.downgrade();
        view.read_with(cx, |v, _| {
            let p = v
                .library_source()
                .iter()
                .find(|p| p.path() == path)
                .unwrap();
            let mut items = vec![
                MenuItem::new("open"),
                MenuItem::new("folder"),
                MenuItem::new("remove"),
            ];
            v.add_library_actions(&mut items, p, &weak);
            items.into_iter().map(|i| i.label.to_string()).collect()
        })
    };

    refresh_and_wait(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.project_cover(&path), Some(root_cover.clone()));
        assert!(!v.library.prefs.covers.contains_key(&path));
    });
    let labels = menu_labels(cx);
    assert!(labels.iter().any(|l| l == "Change cover…"));
    assert!(!labels.iter().any(|l| l == "Remove cover"));

    // A manual cover takes precedence over the project-root cover and enables Remove cover.
    view.update(cx, |v, cx| {
        v.set_cover(path.clone(), Some(manual_cover.clone()), cx)
    });
    view.read_with(cx, |v, _| {
        assert_eq!(v.project_cover(&path), Some(manual_cover.clone()));
    });
    let labels = menu_labels(cx);
    assert!(labels.iter().any(|l| l == "Change cover…"));
    assert!(labels.iter().any(|l| l == "Remove cover"));

    // Removing the manual cover reverts to the project-root cover without deleting either file.
    view.update(cx, |v, cx| v.set_cover(path.clone(), None, cx));
    view.read_with(cx, |v, _| {
        assert_eq!(v.project_cover(&path), Some(root_cover.clone()));
    });
    assert!(manual_cover.exists() && root_cover.exists());

    // Editing the root cover in place bumps cover_revision on refresh so GPUI reloads it.
    let before_rev = view.read_with(cx, |v, _| v.library.cover_revision);
    image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 200, 90, 255]))
        .save(&root_cover)
        .unwrap();
    refresh_and_wait(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.project_cover(&path), Some(root_cover.clone()));
        assert!(v.library.cover_revision > before_rev);
    });

    // Deleting the root cover clears it on refresh and restores Choose cover….
    std::fs::remove_file(&root_cover).unwrap();
    refresh_and_wait(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.project_cover(&path), None);
    });
    let labels = menu_labels(cx);
    assert!(labels.iter().any(|l| l == "Choose cover…"));
    assert!(!labels.iter().any(|l| l == "Remove cover"));
}

#[cfg(debug_assertions)]
pub(super) mod navigation;
