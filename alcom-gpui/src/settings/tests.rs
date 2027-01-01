/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Contract tests for the settings surface (ticket #016): the pure
//! behaviour functions pin the old UI's contracts, and the persistence
//! tests pin the round trip — mutate through the screen, reload through the
//! core, and the value is visible (the old UI's restart-visibility promise).

use crate::test_support::test_env;
use std::time::Duration;

use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::operations::settings::TauriSyncWithLitedbMode;
use alcom_core::state::GuiConfigState;
use vrc_get_vpm::io::DefaultEnvironmentIo;

use super::*;
use crate::app::AppEnv;
use crate::settings_surface::{
    backup_path_warning_keys, project_path_warning_keys, sync_mode_warning_keys,
};

/// The global info a Linux test run sees (the old fixture's shape).
pub(crate) fn linux_global() -> SettingsGlobal {
    SettingsGlobal {
        default_unity_arguments: vec![],
        os_type: "Linux".to_string(),
        os_info: "Test OS".to_string(),
        arch: "x86_64".to_string(),
        webview_version: "unknown".to_string(),
        version: "0.0.0-test".to_string(),
        commit_hash: None,
        app_data: String::new(),
        vpm_home_folder: "/home/tester/VRCGET".to_string(),
        check_for_updates: false,
        should_install_deep_link: false,
        registers_alcom_scheme: true,
    }
}

/// A screen over the throwaway environment with the given loaded data.
fn screen_with(env: AppEnv, data: SettingsData) -> SettingsScreen {
    let mut screen = SettingsScreen::new(env, linux_global());
    screen.seed_for_capture(data, "en".to_string(), "system".to_string());
    screen
}

pub(crate) fn empty_data() -> SettingsData {
    SettingsData {
        default_project_path: String::new(),
        project_backup_path: String::new(),
        unity_hub: String::new(),
        unity_cli: None,
        unity_paths: vec![],
        show_prerelease_packages: false,
        use_official_repository: true,
        use_curated_repository: true,
        backup_format: "default".to_string(),
        release_channel: "stable".to_string(),
        use_alcom_for_vcc_protocol: true,
        default_unity_arguments: None,
        unity_environment_variables: indexmap::IndexMap::new(),
        gui_animation: true,
        gui_compact: false,
        unity_hub_access_method: UnityHubAccessMethod::ReadConfig,
        exclude_vpm_packages_from_backup: false,
        project_list_sync_mode: TauriSyncWithLitedbMode::AskForUser,
        libxml2_missing_action: Libxml2MissingAction::Ask,
        libxml2_bundled_available: false,
    }
}

/// Drains until no write is in flight (the operations run on the real
/// runtime; the screen's bookkeeping is synchronous).
fn settle_writes(screen: &mut SettingsScreen, runtime: &tokio::runtime::Runtime) {
    runtime.block_on(async {
        while !screen.writes.is_empty() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
}

#[test]
fn hub_access_methods_match_the_old_select_order() {
    assert_eq!(
        HUB_ACCESS_METHODS,
        [
            UnityHubAccessMethod::ReadConfig,
            UnityHubAccessMethod::CallHub,
            UnityHubAccessMethod::CallCli,
        ]
    );
}

#[test]
fn libxml2_options_gate_use_bundled() {
    // The old select: Ask, [UseBundled if bundled or current], Ignore.
    assert_eq!(
        libxml2_action_options(Libxml2MissingAction::Ask, false),
        vec![Libxml2MissingAction::Ask, Libxml2MissingAction::Ignore]
    );
    assert_eq!(
        libxml2_action_options(Libxml2MissingAction::Ask, true),
        vec![
            Libxml2MissingAction::Ask,
            Libxml2MissingAction::UseBundled,
            Libxml2MissingAction::Ignore,
        ]
    );
    // Current UseBundled stays listed even without a bundled library.
    assert_eq!(
        libxml2_action_options(Libxml2MissingAction::UseBundled, false),
        vec![
            Libxml2MissingAction::Ask,
            Libxml2MissingAction::UseBundled,
            Libxml2MissingAction::Ignore,
        ]
    );
}

#[test]
fn displayed_unity_arguments_falls_back_to_defaults() {
    let defaults = ["-nographics".to_string()];
    assert_eq!(
        displayed_unity_arguments(None, &defaults),
        defaults.as_slice()
    );
    let configured = ["-batchmode".to_string()];
    assert_eq!(
        displayed_unity_arguments(Some(&configured), &defaults),
        configured.as_slice()
    );
}

#[test]
fn project_path_warnings_match_the_old_predicates() {
    // Whitespace is warned everywhere.
    assert_eq!(
        project_path_warning_keys("/home/a b", false, ""),
        vec!["settings:warning:whitespace"]
    );
    // The non-ASCII warning is Windows-only; the in-app-data warning also
    // needs a non-empty app-data path.
    assert_eq!(
        project_path_warning_keys("/home/あ", true, ""),
        vec!["settings:warning:non-ascii"]
    );
    assert_eq!(
        project_path_warning_keys("/home/あ", true, "/appdata"),
        vec!["settings:warning:non-ascii"]
    );
    assert_eq!(
        project_path_warning_keys("/appdata/x", true, "/appdata"),
        vec!["settings:warning:in-app-data"]
    );
    // On Linux the Windows-only warnings never fire.
    assert!(project_path_warning_keys("/appdata/x", false, "/appdata").is_empty());
}

#[test]
fn backup_path_warning_is_windows_in_app_data_only() {
    assert!(backup_path_warning_keys("/home/a b", true, "/appdata").is_empty());
    assert_eq!(
        backup_path_warning_keys("/appdata/x", true, "/appdata"),
        vec!["settings:warning:in-app-data"]
    );
    assert!(backup_path_warning_keys("/appdata/x", false, "/appdata").is_empty());
}

#[test]
fn sync_mode_warnings_match_the_old_component() {
    assert_eq!(
        sync_mode_warning_keys(TauriSyncWithLitedbMode::ProjectsUnion),
        vec!["settings:projects:sync-mode:warning:ProjectsUnion"]
    );
    assert_eq!(
        sync_mode_warning_keys(TauriSyncWithLitedbMode::TrustLitedb),
        vec!["settings:projects:sync-mode:warning:TrustLitedb"]
    );
    assert!(sync_mode_warning_keys(TauriSyncWithLitedbMode::AskForUser).is_empty());
}

#[test]
fn launch_arguments_dialog_contracts() {
    let defaults = vec!["-nographics".to_string()];
    // Default view: shows the defaults, saves null, never errors.
    let dialog = LaunchArgumentsDialog {
        customize: false,
        args: vec!["-batchmode".to_string()],
        default_args: defaults.clone(),
    };
    assert_eq!(dialog.displayed(), defaults.as_slice());
    assert_eq!(dialog.current_value(), None);
    assert_eq!(dialog.error_key(), None);

    // Customizing an empty argument errors and the Save button disables.
    let dialog = LaunchArgumentsDialog {
        customize: true,
        args: vec!["-batchmode".to_string(), String::new()],
        default_args: defaults,
    };
    assert_eq!(
        dialog.displayed(),
        ["-batchmode".to_string(), String::new()].as_slice()
    );
    assert_eq!(
        dialog.error_key(),
        Some("projects:hint:some arguments are empty")
    );
    assert_eq!(
        dialog.current_value(),
        Some(vec!["-batchmode".to_string(), String::new()])
    );
}

#[test]
fn environment_variables_dialog_error_cascade() {
    let entry = |name: &str, value: &str| (name.to_string(), value.to_string());
    let dialog = |entries: Vec<(String, String)>| EnvironmentVariablesDialog {
        entries,
        case_insensitive_names: false,
    };

    assert_eq!(dialog(vec![]).error_key(), None);
    assert_eq!(
        dialog(vec![entry("", "x")]).error_key(),
        Some("settings:hint:some environment variable names are empty")
    );
    assert_eq!(
        dialog(vec![entry("A=B", "x")]).error_key(),
        Some("settings:hint:environment variable name contains invalid char")
    );
    assert_eq!(
        dialog(vec![entry("A\0", "x")]).error_key(),
        Some("settings:hint:environment variable name contains invalid char")
    );
    assert_eq!(
        dialog(vec![entry("A", "x"), entry("A", "y")]).error_key(),
        Some("settings:hint:duplicated environment variable names")
    );
    // Empty names win over invalid characters, which win over duplicates,
    // which win over invalid values.
    assert_eq!(
        dialog(vec![entry("", "x"), entry("A", "y"), entry("A", "z")]).error_key(),
        Some("settings:hint:some environment variable names are empty")
    );
    assert_eq!(
        dialog(vec![entry("A", "x"), entry("A", "y"), entry("B", "z\0")]).error_key(),
        Some("settings:hint:duplicated environment variable names")
    );
    assert_eq!(
        dialog(vec![entry("A", "x"), entry("B", "z\0")]).error_key(),
        Some("settings:hint:environment variable value contains invalid char")
    );
    // Windows compares names case-insensitively; other platforms do not.
    let windows = EnvironmentVariablesDialog {
        entries: vec![entry("A", "x"), entry("a", "y")],
        case_insensitive_names: true,
    };
    assert_eq!(
        windows.error_key(),
        Some("settings:hint:duplicated environment variable names")
    );
    assert_eq!(
        dialog(vec![entry("A", "x"), entry("a", "y")]).error_key(),
        None
    );
    assert_eq!(
        dialog(vec![entry("A", "x")]).current_value(),
        vec![("A".to_string(), "x".to_string())]
    );
}

#[test]
fn launch_arguments_dialog_ops_follow_the_old_reorderable_list() {
    let dialog = |args: Vec<&str>| LaunchArgumentsDialog {
        customize: true,
        args: args.into_iter().map(String::from).collect(),
        default_args: vec![],
    };

    // `context.add(defaultValue, { after: id })`: an empty argument goes
    // in after the row; the last row appends.
    let mut dialog = dialog(vec!["-a", "-b"]);
    dialog.add_after(0);
    assert_eq!(dialog.args, vec!["-a", "", "-b"]);
    dialog.add_after(2);
    assert_eq!(dialog.args, vec!["-a", "", "-b", ""]);

    // `context.remove(id)`; an out-of-range index stays inert.
    dialog.remove(1);
    assert_eq!(dialog.args, vec!["-a", "-b", ""]);
    dialog.remove(99);
    assert_eq!(dialog.args, vec!["-a", "-b", ""]);

    // `swap(i, i - 1)` / `swap(i, i + 1)`: the first row's up and the
    // last row's down render disabled; the ops stay inert as well.
    dialog.move_up(0);
    assert_eq!(dialog.args, vec!["-a", "-b", ""]);
    dialog.move_up(1);
    assert_eq!(dialog.args, vec!["-b", "-a", ""]);
    dialog.move_down(0);
    assert_eq!(dialog.args, vec!["-a", "-b", ""]);
    dialog.move_down(2);
    assert_eq!(dialog.args, vec!["-a", "-b", ""]);
}

#[test]
fn environment_variables_dialog_ops_follow_the_old_reorderable_list() {
    let entry = |name: &str, value: &str| (name.to_string(), value.to_string());
    let mut dialog = EnvironmentVariablesDialog {
        entries: vec![entry("A", "1"), entry("B", "2")],
        case_insensitive_names: false,
    };

    // `context.add(emptyEnvironmentVariable, { after: id })`.
    dialog.add_after(0);
    assert_eq!(
        dialog.entries,
        vec![entry("A", "1"), entry("", ""), entry("B", "2")]
    );

    // `context.remove(id)`; an out-of-range index stays inert.
    dialog.remove(1);
    assert_eq!(dialog.entries, vec![entry("A", "1"), entry("B", "2")]);
    dialog.remove(99);
    assert_eq!(dialog.entries, vec![entry("A", "1"), entry("B", "2")]);

    // The swaps: inert on the ends, swap in the middle.
    dialog.move_up(0);
    assert_eq!(dialog.entries, vec![entry("A", "1"), entry("B", "2")]);
    dialog.move_down(1);
    assert_eq!(dialog.entries, vec![entry("A", "1"), entry("B", "2")]);
    dialog.move_up(1);
    assert_eq!(dialog.entries, vec![entry("B", "2"), entry("A", "1")]);
    dialog.move_down(0);
    assert_eq!(dialog.entries, vec![entry("A", "1"), entry("B", "2")]);
}

#[test]
fn saving_a_preference_keeps_changes_from_another_session() {
    let (env, _dir, runtime) = test_env();
    let mut other = env.clone();
    other.config =
        std::sync::Arc::new(runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap());
    let mut first = screen_with(env.clone(), empty_data());
    let mut second = screen_with(other, empty_data());

    first.set_backup_format("zip-store".to_string());
    settle_writes(&mut first, &runtime);
    let before = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(before.get().backup_format, "zip-store");

    second.set_theme("dark".to_string());
    settle_writes(&mut second, &runtime);

    let saved = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(saved.get().theme, "dark");
    assert_eq!(saved.get().backup_format, "zip-store");
}

#[test]
fn settings_round_trip_is_visible_after_reload() {
    let (env, dir, runtime) = test_env();
    let io_root = dir.path().to_path_buf();
    let io = DefaultEnvironmentIo::new(io_root.into_boxed_path());

    // The load pipeline runs end to end: spawn, drain, loaded.
    let mut screen = SettingsScreen::new(env.clone(), linux_global());
    screen.load_on_open();
    assert!(!screen.updating_unity_paths(), "no Hub scan to wait for");
    runtime.block_on(async {
        while screen.load.is_loading() {
            assert!(
                !screen
                    .drain()
                    .iter()
                    .any(|e| matches!(e, SettingsSurfaceEffect::Reload))
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let data = screen
        .load
        .data()
        .expect("the settings query loads in a throwaway environment");
    assert_eq!(data.backup_format, "default");
    assert!(data.use_official_repository);

    // Mutate through the screen's setters (the old mutations' surfaces).
    let mut screen = screen_with(env.clone(), empty_data());
    screen.set_backup_format("zip-store".to_string());
    screen.set_release_channel_beta(true);
    screen.set_gui_animation(false);
    screen.set_show_prerelease(true);
    screen.set_exclude_vpm_packages_from_backup(true);
    screen.set_project_list_sync_mode(TauriSyncWithLitedbMode::TrustLitedb);
    screen.set_unity_hub_access_method(UnityHubAccessMethod::CallHub);
    screen.set_libxml2_missing_action(Libxml2MissingAction::Ignore);
    screen.set_language("ja".to_string());
    screen.set_theme("dark".to_string());
    assert_eq!(screen.language(), "ja");
    assert_eq!(screen.theme(), "dark");
    settle_writes(&mut screen, &runtime);

    // The optimistic values survived: no rollback happened.
    let data = screen.load.data().expect("still loaded");
    assert_eq!(data.backup_format, "zip-store");
    assert!(data.show_prerelease_packages);

    // Config-surface fields persisted to the shared config file.
    let config = runtime.block_on(GuiConfigState::new_load(&io)).unwrap();
    let config = config.get();
    assert_eq!(config.backup_format, "zip-store");
    assert_eq!(config.release_channel, "beta");
    assert!(!config.gui_animation);
    assert!(config.exclude_vpm_packages_from_backup);
    assert_eq!(
        config.unity_hub_access_method,
        UnityHubAccessMethod::CallHub
    );
    assert_eq!(config.libxml2_missing_action, Libxml2MissingAction::Ignore);
    assert_eq!(config.language, "ja");
    assert_eq!(config.theme, "dark");

    // Settings-file fields persisted to the settings file.
    let settings = runtime.block_on(env.settings.load(&io)).unwrap();
    assert!(settings.show_prerelease_packages());
    assert!(matches!(
        settings.project_list_sync_mode(),
        vrc_get_vpm::environment::SyncWithLitedbMode::TrustLitedb
    ));

    // A fresh reader of the same files sees the values (restart visibility).
    let config2 = runtime.block_on(GuiConfigState::new_load(&io)).unwrap();
    assert_eq!(config2.get().language, "ja");
}

#[test]
fn dialog_saves_persist_and_close_on_success() {
    let (env, _dir, runtime) = test_env();

    // Launch arguments: customize, set, save.
    let mut screen = screen_with(env.clone(), empty_data());
    screen.dialog = Some(SettingsDialog::LaunchArguments(LaunchArgumentsDialog {
        customize: true,
        args: vec!["-nographics".to_string(), "-batchmode".to_string()],
        default_args: vec![],
    }));
    screen.save_launch_arguments();
    runtime.block_on(async {
        while screen.dialog_save_rx.is_some() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    assert!(
        screen.dialog.is_none(),
        "a successful save closes the dialog"
    );
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(
        config.get().default_unity_arguments,
        Some(vec!["-nographics".to_string(), "-batchmode".to_string()])
    );

    // Environment variables: add, save; an invalid list never saves.
    let mut screen = screen_with(env.clone(), empty_data());
    screen.dialog = Some(SettingsDialog::EnvironmentVariables(
        EnvironmentVariablesDialog {
            entries: vec![("MY_VAR".to_string(), "1".to_string())],
            case_insensitive_names: false,
        },
    ));
    screen.save_environment_variables();
    runtime.block_on(async {
        while screen.dialog_save_rx.is_some() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(config.get().unity_environment_variables["MY_VAR"], "1");

    // The invalid list is rejected client-side: the dialog stays open.
    let mut screen = screen_with(env.clone(), empty_data());
    screen.dialog = Some(SettingsDialog::EnvironmentVariables(
        EnvironmentVariablesDialog {
            entries: vec![
                ("A".to_string(), "x".to_string()),
                ("A".to_string(), "y".to_string()),
            ],
            case_insensitive_names: false,
        },
    ));
    screen.save_environment_variables();
    let _ = screen.drain();
    assert!(screen.dialog.is_some());
    assert!(screen.dialog_save_rx.is_none());
}

#[test]
fn reordered_lists_persist_in_order() {
    let (env, _dir, runtime) = test_env();

    // Launch arguments: reorder through the dialog ops, save.
    let mut screen = screen_with(env.clone(), empty_data());
    screen.dialog = Some(SettingsDialog::LaunchArguments(LaunchArgumentsDialog {
        customize: true,
        args: vec!["-a".to_string(), "-b".to_string(), "-c".to_string()],
        default_args: vec![],
    }));
    if let Some(SettingsDialog::LaunchArguments(dialog)) = screen.dialog.as_mut() {
        dialog.move_up(2); // [-a, -c, -b]
        dialog.add_after(0); // [-a, "", -c, -b]
        dialog.remove(1); // [-a, -c, -b]
    }
    screen.save_launch_arguments();
    runtime.block_on(async {
        while screen.dialog_save_rx.is_some() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(
        config.get().default_unity_arguments,
        Some(vec!["-a".to_string(), "-c".to_string(), "-b".to_string()])
    );

    // Environment variables: reorder through the dialog ops, save; the
    // map round trip keeps the row order (the old UI's object keys).
    let mut screen = screen_with(env.clone(), empty_data());
    screen.dialog = Some(SettingsDialog::EnvironmentVariables(
        EnvironmentVariablesDialog {
            entries: vec![
                ("A".to_string(), "1".to_string()),
                ("B".to_string(), "2".to_string()),
            ],
            case_insensitive_names: false,
        },
    ));
    if let Some(SettingsDialog::EnvironmentVariables(dialog)) = screen.dialog.as_mut() {
        dialog.move_up(1); // [B, A]
    }
    screen.save_environment_variables();
    runtime.block_on(async {
        while screen.dialog_save_rx.is_some() {
            let _ = screen.drain();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let config = runtime.block_on(GuiConfigState::new_load(&env.io)).unwrap();
    assert_eq!(
        config
            .get()
            .unity_environment_variables
            .iter()
            .collect::<Vec<_>>(),
        vec![
            (&"B".to_string(), &"2".to_string()),
            (&"A".to_string(), &"1".to_string()),
        ]
    );
}

#[test]
fn failed_language_write_restores_the_mirror_and_throws() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    // The selector applies the language immediately; simulate the applied
    // mirror and an in-flight write whose task failed.
    *screen.language_mut() = "ja".to_string();
    let (tx, rx) = unbounded_channel();
    tx.send(TaskEvent::Finished(Err(RustError::from(
        "write failed".to_string(),
    ))))
    .unwrap();
    screen.writes.push_back(PendingWrite {
        previous: PreviousSetting::Language("en".to_string()),
        rx,
    });
    let effects = screen.drain();
    assert_eq!(screen.language(), "en");
    assert!(screen.writes.is_empty());
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, SettingsSurfaceEffect::Language(code) if code == "en"))
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, SettingsSurfaceEffect::Thrown(_)))
    );
}

#[test]
fn failed_backup_format_write_restores_the_data_field() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    // The selector optimistically updates the loaded field; a failed write
    // rolls the field back and throws (this field carries no mirror effect).
    if let Some(data) = screen.load.data_mut() {
        data.backup_format = "zip-best".to_string();
    }
    let (tx, rx) = unbounded_channel();
    tx.send(TaskEvent::Finished(Err(RustError::from(
        "write failed".to_string(),
    ))))
    .unwrap();
    screen.writes.push_back(PendingWrite {
        previous: PreviousSetting::BackupFormat("default".to_string()),
        rx,
    });
    let effects = screen.drain();
    assert_eq!(
        screen.load.data().map(|data| data.backup_format.clone()),
        Some("default".to_string())
    );
    assert!(screen.writes.is_empty());
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, SettingsSurfaceEffect::Thrown(_)))
    );
}

/// ADR-0004: the settings reload reroutes through the core's singleton
/// hub-update seam — a refresh already running elsewhere is joined and its
/// result received, instead of the reload racing a raw connection with its
/// own discovery. The fake hub logs every invocation, so "joined" is
/// observable: the hub runs exactly once for both callers.
#[cfg(unix)]
#[test]
fn reload_joins_the_running_singleton_update() {
    use std::os::unix::fs::PermissionsExt;

    let (env, _dir, runtime) = test_env();
    let io = env.io.clone();

    // The fake hub: logs every invocation, then waits for the sentinel
    // before reporting one China editor (the core e2e test's script, plus
    // the call log the join assertion counts).
    let hub_dir = tempfile::tempdir().unwrap();
    let hub_path = hub_dir.path().join("fake-hub");
    let sentinel = hub_dir.path().join("sentinel");
    let call_log = hub_dir.path().join("calls");
    std::fs::write(
        &hub_path,
        format!(
            "#!/bin/sh\necho call >> {}\nwhile [ ! -f {} ]; do sleep 0.02; done\necho '2022.3.62f1c1 (x86_64) installed at /opt/unity/2022.3.62f1c1'\n",
            call_log.display(),
            sentinel.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&hub_path, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Point the settings at the fake hub; switch the access method.
    runtime.block_on(async {
        let mut settings = env.settings.load_mut(&io).await.unwrap();
        settings.set_unity_hub_path(hub_path.to_str().unwrap());
        settings.save().await.unwrap();
        let mut config = env.config.load_mut().await.unwrap();
        config.unity_hub_access_method = UnityHubAccessMethod::CallHub;
        config.save().await.unwrap();
    });

    // Caller A: a refresh already running elsewhere (the setup re-check's
    // shape) — it claims the singleton, then blocks on the sentinel.
    let running_env = env.clone();
    let running = runtime.spawn(async move {
        running_env
            .unity_hub_update
            .update(&running_env.settings, &running_env.config, &running_env.io)
            .await
    });
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !env
                .unity_hub_update
                .is_loading_from_unity_hub_in_progress()
                .await
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the running update claims the singleton");
    });

    // Caller B: the settings reload button. It must join A's running
    // update: give it the window to reach the singleton — or, were it to
    // race a raw connection, to call the hub a second time.
    let mut screen = SettingsScreen::new(env.clone(), linux_global());
    screen.reload_unity_from_hub();
    runtime.block_on(async { tokio::time::sleep(Duration::from_millis(150)).await });

    // Let the fake hub report; both callers settle.
    std::fs::write(&sentinel, b"").unwrap();
    assert!(runtime.block_on(running).unwrap().unwrap());
    let mut saw_reload = false;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            while screen.updating_unity_paths() {
                for effect in screen.drain() {
                    saw_reload |= matches!(effect, SettingsSurfaceEffect::Reload);
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the joined reload settles");
    });

    // The hub ran exactly once — B joined A's update instead of re-running
    // the discovery — and B received the success result.
    let calls = std::fs::read_to_string(&call_log).unwrap();
    assert_eq!(calls.lines().count(), 1, "the reload joined, not re-ran");
    assert!(saw_reload, "the joined reload settled successfully");
}
#[test]
fn a_refresh_started_before_a_change_cannot_replace_the_new_value() {
    let (env, _dir, runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    let (tx, rx) = unbounded_channel();
    screen.load_rx = Some(rx);
    tx.send(TaskEvent::Finished(Ok(empty_data()))).unwrap();

    screen.set_backup_format("zip-store".into());
    screen.set_backup_format("zip-best".into());
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while screen.load_rx.is_some() || !screen.writes.is_empty() {
                screen.drain();
                assert_eq!(screen.load.data().unwrap().backup_format, "zip-best");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    });
    assert_eq!(screen.env.config.get().backup_format, "zip-best");
}

#[test]
fn failed_edits_roll_back_to_the_last_saved_value() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    *screen.language_mut() = "ja".into();
    let pending = ["en", "de"].map(|previous| {
        let (tx, rx) = unbounded_channel();
        screen.writes.push_back(PendingWrite {
            previous: PreviousSetting::Language(previous.into()),
            rx,
        });
        tx.send(TaskEvent::Started).unwrap();
        tx
    });
    screen.drain();
    assert_eq!(screen.writes.len(), 2);
    let failed = || TaskEvent::Finished(Err(RustError::from("write failed".to_string())));
    pending[0].send(failed()).unwrap();
    screen.drain();
    assert_eq!(screen.language(), "ja");
    pending[1].send(failed()).unwrap();
    screen.drain();
    assert_eq!(screen.language(), "en");
    assert!(screen.writes.is_empty());
}

#[test]
fn failed_saves_restore_each_switch_and_the_original_enum_values() {
    let (env, dir, runtime) = test_env();
    // Block both settings files in this disposable profile. A directory at
    // the destination reliably rejects atomic replacement even as root.
    std::fs::create_dir_all(dir.path().join("vrc-get/gui-config.json")).unwrap();
    std::fs::create_dir_all(dir.path().join("settings.json")).unwrap();
    let mut data = empty_data();
    data.unity_hub_access_method = UnityHubAccessMethod::CallCli;
    data.project_list_sync_mode = TauriSyncWithLitedbMode::TrustLitedb;
    data.libxml2_missing_action = Libxml2MissingAction::Ignore;
    let mut screen = screen_with(env, data);
    screen.set_gui_animation(false);
    screen.set_gui_compact(true);
    screen.set_use_alcom_for_vcc_protocol(false);
    screen.set_exclude_vpm_packages_from_backup(true);
    screen.set_show_prerelease(true);
    screen.set_use_official_repository(false);
    screen.set_use_curated_repository(false);
    screen.set_unity_hub_access_method(UnityHubAccessMethod::ReadConfig);
    screen.set_project_list_sync_mode(TauriSyncWithLitedbMode::AskForUser);
    screen.set_libxml2_missing_action(Libxml2MissingAction::Ask);

    let current = screen.load.data().unwrap();
    assert!(!current.gui_animation && current.gui_compact);
    assert!(!current.use_alcom_for_vcc_protocol && current.exclude_vpm_packages_from_backup);
    assert!(
        current.show_prerelease_packages
            && !current.use_official_repository
            && !current.use_curated_repository
    );
    settle_writes(&mut screen, &runtime);
    let saved = screen.load.data().unwrap();
    assert!(saved.gui_animation && !saved.gui_compact);
    assert!(saved.use_alcom_for_vcc_protocol && !saved.exclude_vpm_packages_from_backup);
    assert!(
        !saved.show_prerelease_packages
            && saved.use_official_repository
            && saved.use_curated_repository
    );
    assert_eq!(saved.unity_hub_access_method, UnityHubAccessMethod::CallCli);
    assert_eq!(
        saved.project_list_sync_mode,
        TauriSyncWithLitedbMode::TrustLitedb
    );
    assert_eq!(saved.libxml2_missing_action, Libxml2MissingAction::Ignore);
}

#[test]
fn interrupted_dialog_save_keeps_the_draft_and_allows_retry() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    screen.open_launch_arguments_dialog();
    let (tx, rx) = unbounded_channel();
    screen.dialog_save_rx = Some(rx);
    tx.send(TaskEvent::Started).unwrap();
    drop(tx);

    assert!(matches!(
        screen.drain().as_slice(),
        [SettingsSurfaceEffect::Thrown(_)]
    ));
    assert!(screen.dialog.is_some());
    assert!(!screen.saving_dialog());
    assert!(screen.drain().is_empty());
}

#[test]
fn interrupted_tasks_release_settings_and_editor_controls() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = screen_with(env, empty_data());
    screen.hub_sync = HubSync::Discovering(unbounded_channel().1);
    screen.misc_rx.push(unbounded_channel().1);
    assert_eq!(screen.drain().len(), 2);
    assert!(!screen.saving_changes());
    assert!(!screen.updating_unity_paths());
    screen.load_rx = Some(unbounded_channel().1);
    assert!(matches!(
        screen.drain().as_slice(),
        [SettingsSurfaceEffect::Thrown(_)]
    ));
    assert!(!screen.refreshing());
    assert!(matches!(screen.load, SettingsLoad::Failed(_)));
}
