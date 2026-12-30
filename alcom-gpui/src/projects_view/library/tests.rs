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

#[test]
fn filters_and_selection_use_identity_not_display_name() {
    let (env, _dir, _runtime) = test_env();
    let mut view = library_view(env);
    assert!(view.native_library_open());
    let selected = "/home/tester/Projects/AvatarWorld";
    view.library.select(selected.into());
    let current = |view: &ProjectsView| {
        view.library
            .current(&view.library_projects())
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
    assert_eq!(view.library.next("down", &[]), None);
    view.library.filter = Filter::Avatars;
    for text in ["AVATAR", "2022.3.62", "/tester/projects/"] {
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
        v.library.prefs.collapsed = true;
        v.library.prefs.hide_covers = true;
        v.set_layout(LibraryView::List, cx);
    });
    drive_until(cx, "the list preference", |_| {
        env.config
            .get()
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
            .project_library
            .as_ref()
            .is_some_and(|p| p.covers.contains_key(path))
    });
    let reloaded = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    let config = reloaded.get();
    let saved = config.project_library.as_ref().unwrap();
    assert!(saved.collapsed && !saved.hide_covers);
    assert_eq!(saved.view, LibraryView::List);
    assert_eq!(config.project_view_mode, "List");
    assert_eq!(saved.covers[path], image.to_str().unwrap());
    view.update(cx, |v, cx| v.set_cover(path.into(), None, cx));
    drive_until(cx, "removing the cover", |_| {
        env.config
            .get()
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
    assert_eq!(result.arguments.as_deref(), Some("Unity defaults"));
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
        v.library.prefs.accent = LibraryAccent::Lilac;
        v.library.prefs.collapsed = true;
        v.set_layout(LibraryView::Split, cx);
        v.preference_write.take().unwrap()
    });
    runtime.block_on(completed).unwrap();
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    let saved = config.get();
    view.read_with(cx, |v, _| {
        assert_eq!(saved.project_library.as_ref(), Some(&v.library.prefs));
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

    // A fresh view must launch the same editor without opening the picker.
    env.unity_state.clear_opening(&project);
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

    env.unity_state.clear_opening(&project);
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
