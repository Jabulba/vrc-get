// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::app::AppEnv;
use crate::projects_view::tests::{drive_until, seeded_projects, test_env};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};

fn open<'a>(
    cx: &'a mut TestAppContext,
    env: &AppEnv,
) -> (Entity<ProjectsView>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_settings(cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(1100.)));
    drive_until(cx, "load settings", |cx| {
        view.read_with(cx, |v, _| {
            v.settings.as_ref().unwrap().load.data().is_some()
        })
    });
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

#[gpui::test]
async fn appearance_persists_and_reset_preserves_covers_and_language(cx: &mut TestAppContext) {
    let (env, _dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    view.update(cx, |v, cx| {
        v.set_cover("example".into(), Some("cover.png".into()), cx)
    });
    for id in [
        "List",
        "Split",
        "settings-covers",
        "Blue",
        "Light",
        "Compact",
        "animations",
        "collapse-settings",
        "Language",
        "Deutsch",
    ] {
        click(cx, id);
    }
    drive_until(cx, "save appearance", |_| {
        let config = env.config.get();
        config.gpui.project_library.as_ref().is_some_and(|p| {
            p.accent == LibraryAccent::Blue
                && p.collapsed
                && p.hide_covers
                && p.view == LibraryView::Split
        }) && config.theme == "light"
            && config.language == "de"
            && config.gui_compact
            && !config.gui_animation
    });
    view.update(cx, |v, cx| {
        v.open_projects(cx);
        v.open_settings(cx);
    });
    drive_until(cx, "reload appearance", |cx| {
        view.read_with(cx, |v, _| {
            v.settings
                .as_ref()
                .unwrap()
                .load
                .data()
                .is_some_and(|d| d.gui_compact && !d.gui_animation)
        })
    });
    click(cx, "Reset appearance");
    click(cx, "confirm-setting");
    drive_until(cx, "restore defaults", |_| {
        let config = env.config.get();
        config.gpui.project_library.as_ref().is_some_and(|p| {
            p.accent == LibraryAccent::Mint
                && !p.collapsed
                && !p.hide_covers
                && p.view == LibraryView::Gallery
        }) && config.theme == "dark"
            && !config.gui_compact
            && config.gui_animation
    });
    let config = env.config.get();
    assert_eq!(
        config.gpui.project_library.as_ref().unwrap().covers["example"],
        "cover.png"
    );
    assert_eq!(config.language, "de");
}

#[gpui::test]
async fn credits_list_the_native_app_and_its_dependencies(cx: &mut TestAppContext) {
    let (env, _dir, _rt) = test_env();
    let (_view, cx) = open(cx, &env);
    click(cx, "settings-About");
    click(cx, "licenses");
    let notices = crate::settings::licenses::licenses();
    for notice in notices {
        assert!(!notice.packages.is_empty());
        assert!(!notice.text().is_empty(), "{}", notice.name);
    }
    let packages: std::collections::HashMap<_, _> = notices
        .iter()
        .flat_map(|notice| &notice.packages)
        .map(|p| (p.name.as_str(), p.version.as_str()))
        .collect();
    assert_eq!(packages.get("alcom-gpui"), Some(&env!("CARGO_PKG_VERSION")));
    assert_eq!(packages.get("gpui"), Some(&"0.3.0"));
    assert_eq!(packages.get("gpui_platform"), Some(&"0.3.0"));
    for (platform, expected) in [
        ("gpui_platform_linux", cfg!(target_os = "linux")),
        ("gpui_platform_macos", cfg!(target_os = "macos")),
        ("gpui_platform_windows", cfg!(windows)),
    ] {
        assert_eq!(packages.contains_key(platform), expected, "{platform}");
    }
    for name in ["react", "tauri", "webkit2gtk", "vrc-get-gui"] {
        assert!(!packages.contains_key(name), "{name}");
    }
    for asset in ["ALCOM Icon", "Lucide icons", "React-Toastify icons"] {
        assert!(packages.contains_key(asset), "{asset}");
    }
    assert_eq!(
        packages.contains_key("libxml2"),
        cfg!(feature = "libxml2-bundled")
    );
}

#[gpui::test]
async fn about_explains_disabled_app_updates_and_keeps_package_updates_available(
    cx: &mut TestAppContext,
) {
    let (env, _dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    click(cx, "settings-About");
    assert!(cx.debug_bounds("check-alcom").is_none());
    assert!(cx.debug_bounds("beta-updates").is_none());
    assert!(cx.debug_bounds("app-updates-disabled").is_some());
    click(cx, "settings-Packages");
    click(cx, "show-prerelease");
    view.read_with(cx, |v, _| {
        let data = v.settings.as_ref().unwrap().load.data().unwrap();
        assert!(data.show_prerelease_packages);
        assert_eq!(data.release_channel, "stable");
    });
}

#[gpui::test]
async fn search_keeps_package_prereleases_separate_from_app_updates(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let (view, cx) = open(cx, &env);
    let configure_build = |cx: &mut VisualTestContext, supported: bool| {
        view.update(cx, |v, cx| {
            let mut global = v.settings_global_info();
            global.check_for_updates = supported;
            global.should_install_deep_link = supported;
            let mut screen = SettingsScreen::new(env.clone(), global);
            let d = v.settings.as_ref().unwrap().load.data().unwrap().clone();
            screen.seed_for_capture(d, "en".into(), "dark".into());
            v.close_transients();
            v.settings = Some(screen);
            cx.notify();
        });
        cx.run_until_parked();
    };
    configure_build(cx, false);
    click(cx, "settings-System");
    assert!(cx.debug_bounds("register-links").is_none());
    click(cx, "settings-About");
    assert!(cx.debug_bounds("check-alcom").is_none());
    assert!(cx.debug_bounds("beta-updates").is_none());
    configure_build(cx, true);
    click(cx, "settings-search");
    cx.simulate_input("beta");
    cx.run_until_parked();
    assert!(cx.debug_bounds("beta-updates").is_some());
    assert!(cx.debug_bounds("settings-covers").is_none());
    click(cx, "show-prerelease");
    view.read_with(cx, |v, _| {
        let d = v.settings.as_ref().unwrap().load.data().unwrap();
        assert!(d.show_prerelease_packages);
        assert_ne!(d.release_channel, "beta");
    });
    click(cx, "beta-updates");
    click(cx, "settings-Packages");
    click(cx, "official-repo");
    click(cx, "clear-cache");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("confirm-setting").is_none());
    drive_until(cx, "save independent package and app settings", |_| {
        let d = rt
            .block_on(alcom_core::operations::settings::get_settings(
                &env.settings,
                &env.config,
                &env.io,
            ))
            .unwrap();
        d.release_channel == "beta"
            && d.show_prerelease_packages
            && !d.use_official_repository
            && d.use_curated_repository
    });
    click(cx, "settings-System");
    assert!(cx.debug_bounds("register-links").is_some());
    click(cx, "settings-About");
    click(cx, "Copy details");
    let details = cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(details.contains("WebView  Not used in GPUI"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("".into()));
    click(cx, "issue");
    click(cx, "confirm-setting");
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), details);
    click(cx, "licenses");
    click(cx, "license-0");
    click(cx, "Settings");
    click(cx, "settings-Packages");
    click(cx, "Repositories");
    view.read_with(cx, |v, _| {
        assert!(v.settings.is_none() && v.packages.is_some())
    });
}

#[gpui::test]
async fn project_and_backup_choices_are_saved(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let (view, cx) = open(cx, &env);
    click(cx, "settings-Projects");
    click(cx, "Archive format");
    cx.simulate_keystrokes("up enter");
    for id in [
        "VCC project list sync",
        "Preserve removed projects",
        "exclude-packages",
    ] {
        click(cx, id);
    }
    drive_until(cx, "save backup choices", |_| {
        let d = rt
            .block_on(alcom_core::operations::settings::get_settings(
                &env.settings,
                &env.config,
                &env.io,
            ))
            .unwrap();
        d.project_list_sync_mode == SyncMode::ProjectsUnion
            && d.backup_format == "zip-best"
            && d.exclude_vpm_packages_from_backup
    });
    cx.simulate_resize(size(px(320.), px(790.)));
    click(cx, "settings-Unity");
    assert!(cx.debug_bounds("Find Unity editors").is_some());
    click(cx, "run-setup");
    view.read_with(cx, |v, _| {
        assert!(v.settings.is_none() && v.setup.is_some())
    });
}

#[gpui::test]
async fn launch_options_validate_reorder_and_save(cx: &mut TestAppContext) {
    let (env, _dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    click(cx, "settings-Unity");
    click(cx, "edit-arguments");
    click(cx, "custom-arguments");
    cx.simulate_input("-force-vulkan");
    click(cx, "add-option");
    cx.simulate_input("-batchmode");
    click(cx, "option-Up-1");
    click(cx, "save-launch-settings");
    drive_until(cx, "save arguments", |cx| {
        view.read_with(cx, |v, _| {
            let screen = v.settings.as_ref().unwrap();
            screen.dialog.is_none()
                && screen
                    .load
                    .data()
                    .unwrap()
                    .default_unity_arguments
                    .is_some()
        })
    });
    assert_eq!(
        env.config.get().default_unity_arguments.as_ref().unwrap(),
        &["-batchmode", "-force-vulkan"]
    );

    click(cx, "edit-arguments");
    click(cx, "option-Remove-0");
    assert!(cx.debug_bounds("launch-field-1").is_none());
    click(cx, "close-source-dialog");
    assert!(cx.debug_bounds("launch-field-0").is_none());
    click(cx, "edit-arguments");
    assert!(cx.debug_bounds("launch-field-1").is_some());
    click(cx, "close-source-dialog");

    click(cx, "edit-variables");
    for value in ["local", "preview"] {
        click(cx, "add-option");
        cx.simulate_input("MODE");
        cx.simulate_keystrokes("tab");
        cx.simulate_input(value);
    }
    click(cx, "save-launch-settings");
    view.read_with(cx, |v, _| {
        let Some(SettingsDialog::EnvironmentVariables(form)) = &v.settings.as_ref().unwrap().dialog
        else {
            panic!("expected variables")
        };
        assert!(form.error_key().is_some());
        assert_eq!(form.entries[0].1, "local");
    });
    assert!(env.config.get().unity_environment_variables.is_empty());
    click(cx, "launch-field-2");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("CHANNEL");
    click(cx, "save-launch-settings");
    drive_until(cx, "save environment", |cx| {
        view.read_with(cx, |v, _| {
            let screen = v.settings.as_ref().unwrap();
            screen.dialog.is_none()
                && screen
                    .load
                    .data()
                    .unwrap()
                    .unity_environment_variables
                    .len()
                    == 2
        })
    });
    let cfg = env.config.get();
    assert_eq!(cfg.unity_environment_variables["MODE"], "local");
    assert_eq!(cfg.unity_environment_variables["CHANNEL"], "preview");
}

#[cfg(unix)]
fn start_hub_scan(
    env: &AppEnv,
    dir: &std::path::Path,
    runtime: &tokio::runtime::Runtime,
    cx: &mut TestAppContext,
) -> tokio::task::JoinHandle<std::io::Result<bool>> {
    use std::os::unix::fs::PermissionsExt;

    // A headless Hub with a gate so we can exercise Settings while it runs.
    // Stop if the test drops its temporary directory before opening the gate.
    let hub = dir.join("hub");
    std::fs::write(
        &hub,
        r#"#!/bin/sh
dir=$(dirname "$0")
echo scan >> "$dir/calls"
while [ ! -e "$dir/ready" ]; do
    [ -d "$dir" ] || exit 1
    sleep 0.02
done
[ ! -e "$dir/fail" ] || exit 1
echo '2022.3.62f1 (x86_64) installed at /opt/unity/2022.3.62f1'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&hub, std::fs::Permissions::from_mode(0o755)).unwrap();
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_unity_hub_path(hub.to_str().unwrap());
        settings.save().await.unwrap();
        let mut config = env.config.load_mut().await.unwrap();
        config.unity_hub_access_method = UnityHubAccessMethod::CallHub;
        config.save().await.unwrap();
    });
    let scan = env.clone();
    let running = runtime.spawn(async move {
        scan.unity_hub_update
            .update(&scan.settings, &scan.config, &scan.io)
            .await
    });
    drive_until(cx, "startup scan", |_| dir.join("calls").exists());
    running
}

#[cfg(unix)]
#[gpui::test]
async fn opening_settings_during_discovery_keeps_editors_busy_until_the_new_list_is_ready(
    cx: &mut TestAppContext,
) {
    let (env, dir, runtime) = test_env();
    let running = start_hub_scan(&env, dir.path(), &runtime, cx);

    // Hold discovery open until the initial settings query has rendered.
    let (view, cx) = open(cx, &env);
    click(cx, "settings-Unity");
    assert!(cx.debug_bounds("Reload Hub").is_none());
    assert!(cx.debug_bounds("looking-for-editors").is_some());
    click(cx, "Reloading…");
    click(cx, "add-editor");
    assert!(!cx.did_prompt_for_paths());
    std::fs::write(dir.path().join("ready"), "").unwrap();
    assert!(runtime.block_on(running).unwrap().unwrap());
    drive_until(cx, "refresh editor list", |cx| {
        view.read_with(cx, |v, _| {
            let screen = v.settings.as_ref().unwrap();
            if screen.updating_unity_paths() {
                return false;
            }
            assert!(
                screen
                    .load
                    .data()
                    .unwrap()
                    .unity_paths
                    .iter()
                    .any(|(_, version, from_hub)| version == "2022.3.62f1" && *from_hub)
            );
            true
        })
    });
    assert_eq!(
        std::fs::read_to_string(dir.path().join("calls")).unwrap(),
        "scan\n"
    );
    assert!(cx.debug_bounds("looking-for-editors").is_none());
    assert!(cx.debug_bounds("Reload Hub").is_some());
    click(cx, "add-editor");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
}

#[cfg(unix)]
#[gpui::test]
async fn failed_startup_scan_refreshes_settings_quietly_and_allows_retry(cx: &mut TestAppContext) {
    use alcom_core::operations::settings::add_unity_installation;
    use vrc_get_vpm::version::UnityVersion;

    let (env, dir, runtime) = test_env();
    let add_manual = |version: &str| {
        let path = dir.path().join(version);
        std::fs::write(&path, "").unwrap();
        runtime
            .block_on(add_unity_installation(
                &env.io,
                path.to_str().unwrap(),
                UnityVersion::parse(version).unwrap(),
            ))
            .unwrap();
    };
    add_manual("2019.4.31f1");
    let running = start_hub_scan(&env, dir.path(), &runtime, cx);
    let (view, cx) = open(cx, &env);
    click(cx, "Compact");
    click(cx, "settings-Unity");
    click(cx, "remove-editor-0");
    assert!(cx.debug_bounds("confirm-setting").is_none());

    // A change made elsewhere during the failed scan should still appear.
    add_manual("2022.3.22f1");
    std::fs::write(dir.path().join("fail"), "").unwrap();
    std::fs::write(dir.path().join("ready"), "").unwrap();
    assert!(runtime.block_on(running).unwrap().is_err());
    drive_until(cx, "release editor controls after a failed scan", |cx| {
        view.read_with(cx, |v, _| {
            !v.settings.as_ref().unwrap().updating_unity_paths()
        })
    });
    view.read_with(cx, |v, _| {
        assert!(v.toasts.is_empty());
        let data = v.settings.as_ref().unwrap().load.data().unwrap();
        assert_eq!(data.unity_paths.len(), 2);
        assert!(data.gui_compact);
    });
    std::fs::remove_file(dir.path().join("fail")).unwrap();
    click(cx, "Reload Hub");
    drive_until(cx, "manual retry discovers the Hub editor", |cx| {
        view.read_with(cx, |v, _| {
            let screen = v.settings.as_ref().unwrap();
            !screen.updating_unity_paths() && screen.load.data().unwrap().unity_paths.len() == 3
        })
    });
    assert_eq!(
        std::fs::read_to_string(dir.path().join("calls")).unwrap(),
        "scan\nscan\n"
    );
}

#[gpui::test]
async fn choosing_unity_cli_and_returning_to_discovery(cx: &mut TestAppContext) {
    let (env, dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    click(cx, "settings-Unity");
    click(cx, "recheck-hub");
    drive_until(cx, "finish Hub discovery", |cx| {
        view.read_with(cx, |v, _| !v.library.preferences.rechecking_hub)
    });
    click(cx, "Find Unity editors");
    click(cx, "Use Unity CLI");
    click(cx, "Unity CLI");
    let path = dir.path().join("example-cli");
    std::fs::write(&path, "").unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![path.clone()])
    });
    drive_until(cx, "select CLI", |cx| {
        view.read_with(cx, |v, _| {
            v.settings
                .as_ref()
                .unwrap()
                .load
                .data()
                .unwrap()
                .unity_cli
                .as_deref()
                == path.to_str()
        })
    });
    click(cx, "auto-cli");
    drive_until(cx, "restore automatic discovery", |cx| {
        view.read_with(cx, |v, _| {
            v.settings
                .as_ref()
                .unwrap()
                .load
                .data()
                .unwrap()
                .unity_cli
                .as_deref()
                != path.to_str()
        })
    });
    assert!(env.config.get().gpui.unity_cli_path.is_none());
}
fn wait_for_setup(
    view: &Entity<ProjectsView>,
    cx: &mut VisualTestContext,
    page: Option<SetupPage>,
) {
    drive_until(cx, "setup page ready", |cx| {
        view.read_with(cx, |v, _| {
            v.setup.as_ref().is_some_and(|wizard| {
                wizard.page() == page
                    && !wizard.saving()
                    && !wizard.settings.refreshing()
                    && !wizard.settings.updating_unity_paths()
                    && wizard.settings.load.data().is_some()
            })
        })
    });
}

#[gpui::test]
async fn setup_saves_changes_resumes_at_editor_and_reviews_before_opening_projects(
    cx: &mut TestAppContext,
) {
    use SetupPage::*;
    let (env, dir, rt) = test_env();
    cx.executor().allow_parking();
    let (view, cx) = cx.add_window_view(|_, _| ProjectsView::new(env.clone()));
    cx.simulate_resize(size(px(1280.), px(930.)));
    wait_for_setup(&view, cx, Some(Appearance));
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    assert!(cx.debug_bounds("setup-back").is_none());
    click(cx, "setup-step-2");
    assert_eq!(
        view.read_with(cx, |v, _| v.setup.as_ref().unwrap().page()),
        Some(Appearance)
    );
    for id in [
        "Light",
        "Compact",
        "Blue",
        "settings-covers",
        "Language",
        "Deutsch",
    ] {
        click(cx, id);
    }
    wait_for_setup(&view, cx, Some(Appearance));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(UnityHub));
    click(cx, "Find Unity editors");
    click(cx, "Read Hub configuration");
    wait_for_setup(&view, cx, Some(UnityHub));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(Unity));
    let saved = rt
        .block_on(alcom_core::state::GuiConfigState::new_load(&env.io))
        .unwrap();
    let saved = saved.get();
    assert_eq!(
        saved.gpui.setup_wizard_progress,
        Some(Appearance.as_flag() | UnityHub.as_flag())
    );
    assert_eq!(saved.theme, "light");
    assert_eq!(saved.language, "de");
    assert!(saved.gui_compact);
    let prefs = saved.gpui.project_library.as_ref().unwrap();
    assert!(prefs.hide_covers && prefs.accent == LibraryAccent::Blue);

    // A new root must not run the old pre-editor migration mid-walkthrough.
    view.update(cx, |v, cx| {
        *v = ProjectsView::new(env.clone());
        cx.notify();
    });
    wait_for_setup(&view, cx, Some(Unity));
    assert!(!Unity.is_finished(env.config.get().setup_process_progress));
    click(cx, "setup-step-1");
    wait_for_setup(&view, cx, Some(UnityHub));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(Unity));
    click(cx, "setup-back");
    wait_for_setup(&view, cx, Some(UnityHub));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(Unity));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(ProjectPath));
    let folder = dir.path().join("Example Projects");
    std::fs::create_dir(&folder).unwrap();
    click(cx, "pick-project-folder");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![folder.clone()])
    });
    drive_until(cx, "save project folder", |cx| {
        view.read_with(cx, |v, _| {
            v.settings_form()
                .unwrap()
                .load
                .data()
                .is_some_and(|d| Path::new(&d.default_project_path) == folder)
        })
    });
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(Backups));
    click(cx, "Archive format");
    click(cx, "ZIP · high compression");
    wait_for_setup(&view, cx, Some(Backups));
    click(cx, "setup-next");
    if view.read_with(cx, |v, _| {
        v.setup
            .as_ref()
            .unwrap()
            .nav()
            .pages
            .contains(&SystemSetting)
    }) {
        wait_for_setup(&view, cx, Some(SystemSetting));
        click(cx, "setup-next");
    }
    wait_for_setup(&view, cx, None);
    assert_eq!(env.config.get().backup_format, "zip-best");
    assert!(env.config.get().gpui.setup_wizard_progress.is_some());
    view.update(cx, |v, cx| {
        *v = ProjectsView::new(env.clone());
        cx.notify();
    });
    wait_for_setup(&view, cx, None);
    // The padding above the summary is also part of the edit target.
    let bounds = cx.debug_bounds("review-Backups").unwrap();
    cx.simulate_click(
        gpui::point(bounds.center().x, bounds.origin.y + px(3.)),
        Modifiers::default(),
    );
    cx.run_until_parked();
    wait_for_setup(&view, cx, Some(Backups));
    click(cx, "exclude-packages");
    wait_for_setup(&view, cx, Some(Backups));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, None);
    assert!(view.read_with(cx, |v, _| {
        v.settings_form()
            .unwrap()
            .load
            .data()
            .unwrap()
            .exclude_vpm_packages_from_backup
    }));
    click(cx, "setup-next");
    drive_until(cx, "open projects", |cx| {
        view.read_with(cx, |v, _| v.setup.is_none() && v.library_open())
    });
    assert_eq!(env.config.get().gpui.setup_wizard_progress, None);
    assert!(ProjectsView::new(env).setup.is_none());
}

#[gpui::test]
async fn setup_replay_preserves_settings_and_completed_legacy_flags(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let completed = SetupPage::ALL
        .iter()
        .fold(0, |flags, page| flags | page.as_flag());
    rt.block_on(async {
        let mut config = env.config.load_mut().await.unwrap();
        config.setup_process_progress = completed;
        config.save().await.unwrap();
    });
    let (view, cx) = open(cx, &env);
    click(cx, "settings-Unity");
    cx.simulate_resize(size(px(320.), px(720.)));
    cx.run_until_parked();
    click(cx, "run-setup");
    wait_for_setup(&view, cx, Some(SetupPage::Appearance));
    click(cx, "setup-next");
    wait_for_setup(&view, cx, Some(SetupPage::UnityHub));
    assert_eq!(env.config.get().setup_process_progress, completed);
    click(cx, "exit-setup");
    view.read_with(cx, |v, _| {
        assert!(v.settings.is_some() && v.setup.is_none());
        assert_eq!(v.library.preferences.tab, Tab::Unity);
    });
    click(cx, "run-setup");
    wait_for_setup(&view, cx, Some(SetupPage::UnityHub));
    click(cx, "setup-step-0");
    wait_for_setup(&view, cx, Some(SetupPage::Appearance));
    click(cx, "exit-setup");
    assert!(view.read_with(cx, |v, _| v.settings.is_some()));
}
#[gpui::test]
async fn setup_links_follow_the_build_and_save_for_next_launch(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let flags = SetupPage::pages(false)
        .iter()
        .fold(0, |flags, p| flags | p.as_flag());
    rt.block_on(async {
        let mut config = env.config.load_mut().await.unwrap();
        config.setup_process_progress = flags;
        config.gpui.setup_wizard_progress = Some(flags);
        config.use_alcom_for_vcc_protocol = false;
        config.save().await.unwrap();
    });
    cx.executor().allow_parking();
    let (view, cx) = cx.add_window_view(|_, _| {
        let mut v = ProjectsView::new(env.clone());
        let mut global = v.settings_global_info();
        global.should_install_deep_link = true;
        global.registers_alcom_scheme = true;
        v.setup = SetupScreen::startup(env.clone(), global);
        v
    });
    cx.simulate_resize(size(px(1280.), px(930.)));
    wait_for_setup(&view, cx, Some(SetupPage::SystemSetting));
    click(cx, "register-links");
    wait_for_setup(&view, cx, Some(SetupPage::SystemSetting));
    assert!(env.config.get().use_alcom_for_vcc_protocol);
    click(cx, "setup-next");
    wait_for_setup(&view, cx, None);
    click(cx, "review-SystemSetting");
    wait_for_setup(&view, cx, Some(SetupPage::SystemSetting));
    click(cx, "exit-setup");
    view.read_with(cx, |v, _| assert!(v.setup.is_none() && v.library_open()));
}

#[gpui::test]
async fn reopening_settings_keeps_pending_edits(cx: &mut TestAppContext) {
    let (env, _dir, rt) = test_env();
    let (view, cx) = open(cx, &env);
    let guard = rt.block_on(env.config.load_mut()).unwrap();
    click(cx, "Light");
    click(cx, "Compact");
    click(cx, "animations");
    view.update(cx, |v, cx| {
        v.open_projects(cx);
        v.open_settings(cx);
    });
    cx.run_until_parked();
    drop(guard);
    drive_until(cx, "finish pending settings saves and reload", |cx| {
        !env.config.get().gui_animation
            && view.read_with(cx, |v, _| {
                let screen = v.settings.as_ref().unwrap();
                !screen.refreshing() && !screen.saving_changes()
            })
    });
    view.read_with(cx, |v, _| {
        let screen = v.settings.as_ref().unwrap();
        assert_eq!(env.config.get().theme, "light");
        assert!(screen.load.data().unwrap().gui_compact);
        assert!(!screen.load.data().unwrap().gui_animation);
    });
    // The mirror also drives the duplicate-edit guard.
    click(cx, "System");
    drive_until(cx, "switch back to the previous theme", |_| {
        env.config.get().theme == "system"
    });
}

#[gpui::test]
async fn a_failed_save_after_leaving_settings_reverts_the_theme(cx: &mut TestAppContext) {
    let (env, dir, rt) = test_env();
    let (view, cx) = open(cx, &env);
    let guard = rt.block_on(env.config.load_mut()).unwrap();
    // The temporary profile rejects atomic replacement, even when run as root.
    std::fs::create_dir_all(dir.path().join("vrc-get/gui-config.json")).unwrap();
    click(cx, "Light");
    view.read_with(cx, |v, _| assert_eq!(v.theme_mode(), ThemeMode::Light));
    view.update(cx, |v, cx| v.open_projects(cx));
    cx.run_until_parked();
    drop(guard);
    drive_until(cx, "roll back the failed save while away", |cx| {
        view.read_with(cx, |v, _| v.theme_mode() == ThemeMode::System)
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn tab_keeps_settings_visible_on_a_short_scaled_display(cx: &mut TestAppContext) {
    let (env, _dir, _rt) = test_env();
    let (_, cx) = open(cx, &env);
    cx.simulate_resize(size(px(950.), px(500.)));
    cx.simulate_scale_factor_change(1.5);
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    use crate::projects_view::library::tests::navigation::{focused, tab_to};
    tab_to(cx, "Animations");
    let bounds = cx.debug_bounds("animations").unwrap();
    assert!(
        bounds.bottom() <= px(500.) && bounds.top() > px(0.),
        "Focused switch is offscreen: {bounds:?}"
    );
    assert_eq!(focused(cx)["role"], "Switch");
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn language_picker_updates_controls_search_and_accessibility_without_reopening(
    cx: &mut TestAppContext,
) {
    use crate::projects_view::library::tests::navigation::tree;
    let (env, _dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    cx.simulate_accessibility_activation();
    for language in Language::ALL
        .into_iter()
        .cycle()
        .skip(1)
        .take(Language::ALL.len())
    {
        click(cx, "Language");
        let name = Choice::Language(language).label(language);
        click(cx, name);
        drive_until(cx, "change language", |cx| {
            view.read_with(cx, |v, _| v.language == language)
                && env.config.get().language == language.code()
        });
        cx.run_until_parked();
        let snapshot = tree(cx);
        let has = |key| {
            snapshot["nodes"]
                .as_object()
                .unwrap()
                .values()
                .any(|node| node["aria"]["label"] == language.ui(key))
        };
        assert!(has("common.language"), "{language:?} picker");
        assert!(has("library.search_settings"), "{language:?} search");
        view.update(cx, |v, cx| {
            v.set_settings_search(language.ui("common.language"), cx)
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("Language").is_some(), "{language:?}");
        view.update(cx, |v, cx| v.set_settings_search("", cx));
        cx.run_until_parked();
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn translated_template_link_keeps_the_vcc_directory_name(cx: &mut TestAppContext) {
    use crate::projects_view::library::tests::navigation::tree;
    let (env, _dir, _rt) = test_env();
    let (view, cx) = open(cx, &env);
    cx.simulate_accessibility_activation();
    let lang = Language::ZhHant;
    let title = lang.ui("settings.vcc_templates");
    view.update(cx, |v, cx| {
        v.language = lang;
        v.set_settings_search(title, cx);
    });
    cx.run_until_parked();
    let snapshot = tree(cx);
    let action = snapshot["nodes"]
        .as_object()
        .unwrap()
        .values()
        .find(|node| node["aria"]["label"] == title)
        .expect("VCC templates action");
    let path = action["aria"]["description"].as_str().expect("folder path");
    assert!(std::path::Path::new(path).ends_with("Templates"), "{path}");
}

#[cfg(target_os = "linux")]
impl Workspace {
    pub(in crate::projects_view::library) fn preview_reset(&mut self) {
        self.confirm = Some(Confirmation::Reset);
    }
}
