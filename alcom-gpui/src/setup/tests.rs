/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The wizard's navigation contracts (ticket #018): the old
//! `SetupPageBase`/`StepCard` routing values, checked against the old
//! markup's semantics — plus the rollback path through the shared
//! settings surface (ticket #052, mirroring the settings screen's pair).

use crate::test_support::test_env;
use alcom_core::config::{Libxml2MissingAction, UnityHubAccessMethod};
use alcom_core::operations::settings::TauriSyncWithLitedbMode;

use super::*;
use crate::settings_surface::{PendingWrite, PreviousSetting};

/// The flag values the old `SetupPages::as_flag` sets.
#[test]
fn page_flags_match_the_old_bits() {
    assert_eq!(SetupPage::Appearance.as_flag(), 0x00000001);
    assert_eq!(SetupPage::UnityHub.as_flag(), 0x00000002);
    assert_eq!(SetupPage::ProjectPath.as_flag(), 0x00000004);
    assert_eq!(SetupPage::Backups.as_flag(), 0x00000008);
    assert_eq!(SetupPage::SystemSetting.as_flag(), 0x00000010);
    assert_eq!(SetupPage::Unity.as_flag(), 0x00000020);

    // The flags are distinct bits: one page finishing never finishes
    // another.
    for (index, page) in SetupPage::ALL.iter().enumerate() {
        for (other_index, other) in SetupPage::ALL.iter().enumerate() {
            assert!(
                page.is_finished(page.as_flag()),
                "{} must report itself finished",
                page.id()
            );
            assert_eq!(
                page.is_finished(SetupPage::ALL[other_index].as_flag()),
                index == other_index,
                "{} must not see {}'s flag",
                page.id(),
                other.id()
            );
        }
    }
}

/// The old `migrate_setup_process_progress`: a progress that finished
/// UnityHub without Unity counts Unity as finished too (the Unity page was
/// added after the UnityHub page).
#[test]
fn migration_finishes_unity_when_the_hub_is_finished() {
    assert_eq!(
        SetupPage::migrate_setup_process_progress(SetupPage::UnityHub.as_flag()),
        SetupPage::UnityHub.as_flag() | SetupPage::Unity.as_flag()
    );
    // An empty progress stays empty.
    assert_eq!(SetupPage::migrate_setup_process_progress(0), 0);
    // A progress with Unity finished but not the hub stays as it is.
    assert_eq!(
        SetupPage::migrate_setup_process_progress(SetupPage::Unity.as_flag()),
        SetupPage::Unity.as_flag()
    );
    // Both finished: unchanged.
    let both = SetupPage::UnityHub.as_flag() | SetupPage::Unity.as_flag();
    assert_eq!(SetupPage::migrate_setup_process_progress(both), both);
    // An unrelated page finished: unchanged.
    let appearance = SetupPage::Appearance.as_flag();
    assert_eq!(
        SetupPage::migrate_setup_process_progress(appearance),
        appearance
    );
}

/// The old `pages()`: the navigation order, with the SystemSetting page
/// only under deep-link support.
#[test]
fn pages_gate_system_setting_on_deep_link() {
    let without = SetupPage::pages(false);
    assert_eq!(
        without,
        vec![
            SetupPage::Appearance,
            SetupPage::UnityHub,
            SetupPage::Unity,
            SetupPage::ProjectPath,
            SetupPage::Backups,
        ]
    );
    let with = SetupPage::pages(true);
    assert_eq!(with.len(), 6);
    assert_eq!(with.last(), Some(&SetupPage::SystemSetting));
}

/// The old `first_unfinished`: the first page in navigation order the
/// flags have not finished — `None` when all are.
#[test]
fn first_unfinished_follows_navigation_order() {
    let pages = SetupPage::pages(true);
    assert_eq!(
        SetupPage::first_unfinished(&pages, 0),
        Some(SetupPage::Appearance)
    );
    // UnityHub finished: Unity (the third page) is next.
    assert_eq!(
        SetupPage::first_unfinished(&pages, SetupPage::Appearance.as_flag()),
        Some(SetupPage::UnityHub)
    );
    assert_eq!(
        SetupPage::first_unfinished(
            &pages,
            SetupPage::Appearance.as_flag() | SetupPage::UnityHub.as_flag()
        ),
        Some(SetupPage::Unity)
    );
    // Everything finished: no page.
    let all = SetupPage::ALL
        .iter()
        .fold(0, |acc, page| acc | page.as_flag());
    assert_eq!(SetupPage::first_unfinished(&pages, all), None);
}

/// The old `isInitialView`: no finished page at all — the welcome view.
#[test]
fn initial_view_is_no_finished_page() {
    let nav = |page: Option<SetupPage>, flags: u32| SetupNav {
        pages: SetupPage::pages(false),
        page,
        flags,
    };
    assert!(nav(Some(SetupPage::Appearance), 0).is_initial());
    assert!(!nav(Some(SetupPage::Appearance), SetupPage::Appearance.as_flag()).is_initial());
    // The finish view with a finished page is not the initial view.
    assert!(!nav(None, SetupPage::Backups.as_flag()).is_initial());
}

/// The old `currentPageIndex`: the page's index, `-1` on the finish view
/// or for a page outside the list.
#[test]
fn current_index_locates_the_page() {
    let pages = SetupPage::pages(true);
    let nav = SetupNav {
        pages,
        page: Some(SetupPage::Unity),
        flags: 0,
    };
    assert_eq!(nav.current_index(), 2);
    let finish = SetupNav {
        pages: SetupPage::pages(false),
        page: None,
        flags: 0,
    };
    assert_eq!(finish.current_index(), -1);
    // A page the list does not carry (SystemSetting without deep link).
    let gateless = SetupNav {
        pages: SetupPage::pages(false),
        page: Some(SetupPage::SystemSetting),
        flags: 0,
    };
    assert_eq!(gateless.current_index(), -1);
}

/// The old `prevPage`: the page before the current one; on the finish view
/// (or an unknown page) the last page; `None` on the first page.
#[test]
fn prev_page_walks_backwards() {
    let pages = SetupPage::pages(true);
    let nav = |page: Option<SetupPage>| SetupNav {
        pages: pages.clone(),
        page,
        flags: 0,
    };
    assert_eq!(nav(Some(SetupPage::Appearance)).prev_page(), None);
    assert_eq!(
        nav(Some(SetupPage::UnityHub)).prev_page(),
        Some(SetupPage::Appearance)
    );
    assert_eq!(
        nav(Some(SetupPage::SystemSetting)).prev_page(),
        Some(SetupPage::Backups)
    );
    // The finish view goes back to the last page.
    assert_eq!(nav(None).prev_page(), Some(SetupPage::SystemSetting));
    // An unknown page lands on the last page too.
    let gateless = SetupNav {
        pages: SetupPage::pages(false),
        page: Some(SetupPage::SystemSetting),
        flags: 0,
    };
    assert_eq!(gateless.prev_page(), Some(SetupPage::Backups));
}

/// The old `nextPage`: the first unfinished page strictly after the
/// current one — `None` on the finish view or when nothing follows
/// unfinished.
#[test]
fn next_page_skips_finished_pages() {
    let pages = SetupPage::pages(true);
    let nav = |page: Option<SetupPage>, flags: u32| SetupNav {
        pages: pages.clone(),
        page,
        flags,
    };
    // The finish view: Next closes the wizard (the old "/projects").
    assert_eq!(nav(None, 0).next_page(), None);
    // Nothing finished: the next page in order.
    assert_eq!(
        nav(Some(SetupPage::Appearance), 0).next_page(),
        Some(SetupPage::UnityHub)
    );
    // Finished pages are skipped: UnityHub finished, Unity unfinished.
    assert_eq!(
        nav(Some(SetupPage::Appearance), SetupPage::UnityHub.as_flag()).next_page(),
        Some(SetupPage::Unity)
    );
    // The last page: nothing follows.
    assert_eq!(nav(Some(SetupPage::SystemSetting), 0).next_page(), None);
    // Every page after the current one is finished.
    let all_but_appearance = SetupPage::ALL
        .iter()
        .filter(|page| **page != SetupPage::Appearance)
        .fold(0, |acc, page| acc | page.as_flag());
    assert_eq!(
        nav(Some(SetupPage::Appearance), all_but_appearance).next_page(),
        None
    );
}

/// The old `StepElement`'s two independent ternaries: the icon checks
/// `active` first (a revisited finished page shows the chevron), the color
/// checks `finished` first.
#[test]
fn step_state_prefers_active_for_the_icon_finished_for_the_color() {
    let pages = SetupPage::pages(true);
    let nav = |page: Option<SetupPage>, flags: u32| SetupNav {
        pages: pages.clone(),
        page,
        flags,
    };
    assert_eq!(
        nav(Some(SetupPage::Unity), 0).step_state(SetupPage::Unity),
        StepState::Active
    );
    assert_eq!(
        nav(Some(SetupPage::Unity), SetupPage::Unity.as_flag()).step_state(SetupPage::Unity),
        StepState::ActiveFinished
    );
    assert_eq!(
        nav(Some(SetupPage::Unity), SetupPage::Appearance.as_flag())
            .step_state(SetupPage::Appearance),
        StepState::Finished
    );
    assert_eq!(
        nav(Some(SetupPage::Unity), 0).step_state(SetupPage::Backups),
        StepState::Inactive
    );
    // The finish view: every page keeps its flag-derived state.
    assert_eq!(
        nav(None, SetupPage::Unity.as_flag()).step_state(SetupPage::Unity),
        StepState::Finished
    );
}

/// The StepCard link's enable rule: the old `disabled` is `!(active ||
/// finished)` — the states where clicking navigates.
#[test]
fn step_links_are_enabled_when_active_or_finished() {
    let pages = SetupPage::pages(true);
    let nav = SetupNav {
        pages,
        page: Some(SetupPage::Unity),
        flags: SetupPage::Appearance.as_flag(),
    };
    for page in SetupPage::ALL {
        let clickable = nav.step_state(page) != StepState::Inactive;
        assert_eq!(
            clickable,
            page.is_finished(nav.flags) || nav.page == Some(page),
            "{}'s clickability",
            page.id()
        );
    }
}

/// The global info a Linux test run sees (the old fixture's shape).
fn linux_global() -> SettingsGlobal {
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

/// A wizard over the throwaway environment with the given loaded data.
fn setup_with(env: AppEnv, data: SettingsData) -> SetupScreen {
    let mut screen = SetupScreen::new(env, linux_global(), SetupPage::Appearance);
    screen.seed_for_capture(
        data,
        "en".to_string(),
        "system".to_string(),
        Some(SetupPage::Appearance),
        0,
    );
    screen
}

fn empty_data() -> SettingsData {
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

#[test]
fn failed_language_write_restores_the_mirror_and_throws() {
    let (env, _dir, _runtime) = test_env();
    let mut screen = setup_with(env, empty_data());
    // The selector applies the language immediately; simulate the applied
    // mirror and an in-flight write whose task failed.
    *screen.settings.language_mut() = "ja".to_string();
    let (tx, rx) = unbounded_channel();
    tx.send(TaskEvent::Finished(Err(RustError::from(
        "write failed".to_string(),
    ))))
    .unwrap();
    screen.settings.writes_mut().push_back(PendingWrite {
        previous: PreviousSetting::Language("en".to_string()),
        rx,
    });
    let effects = screen.drain();
    assert_eq!(screen.settings.language(), "en");
    assert!(screen.settings.writes_mut().is_empty());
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
    let mut screen = setup_with(env, empty_data());
    // The selector optimistically updates the loaded field; a failed write
    // rolls the field back and throws (this field carries no mirror effect).
    if let Some(data) = screen.settings.load.data_mut() {
        data.backup_format = "zip-best".to_string();
    }
    let (tx, rx) = unbounded_channel();
    tx.send(TaskEvent::Finished(Err(RustError::from(
        "write failed".to_string(),
    ))))
    .unwrap();
    screen.settings.writes_mut().push_back(PendingWrite {
        previous: PreviousSetting::BackupFormat("default".to_string()),
        rx,
    });
    let effects = screen.drain();
    assert_eq!(
        screen
            .settings
            .load
            .data()
            .map(|data| data.backup_format.clone()),
        Some("default".to_string())
    );
    assert!(screen.settings.writes_mut().is_empty());
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, SettingsSurfaceEffect::Thrown(_)))
    );
}
#[test]
fn resume_distinguishes_legacy_completion_from_pending_review() {
    let flags = SetupPage::pages(false)
        .iter()
        .fold(0, |flags, p| flags | p.as_flag());
    let mut config = GuiConfig {
        setup_process_progress: flags & !SetupPage::Unity.as_flag(),
        ..GuiConfig::default()
    };
    assert!(SetupNav::resume(&config, false).is_none());
    assert_eq!(
        SetupNav::resume(&config, true).unwrap().page,
        Some(SetupPage::SystemSetting)
    );
    config.gpui.setup_wizard_progress = Some(config.setup_process_progress);
    assert_eq!(
        SetupNav::resume(&config, false).unwrap().page,
        Some(SetupPage::Unity)
    );
    config.gpui.setup_wizard_progress = Some(flags);
    assert_eq!(SetupNav::resume(&config, false).unwrap().page, None);
    assert_eq!(
        SetupNav::resume(&config, true).unwrap().page,
        Some(SetupPage::SystemSetting)
    );
}

#[test]
fn navigation_waits_for_saved_progress_and_stays_put_on_error() {
    let (env, _dir, _rt) = test_env();
    let mut screen = setup_with(env, empty_data());
    let (tx, rx) = unbounded_channel();
    screen.saving = Some(rx);
    tx.send(TaskEvent::Started).unwrap();
    assert!(screen.drain().is_empty());
    assert!(screen.saving());
    screen.next();
    tx.send(TaskEvent::Finished(Err(RustError::unrecoverable_str(
        "write failed",
    ))))
    .unwrap();
    assert!(matches!(
        screen.drain().as_slice(),
        [SettingsSurfaceEffect::Thrown(_)]
    ));
    assert!(!screen.saving());
    assert_eq!(screen.page(), Some(SetupPage::Appearance));
    assert_eq!(screen.nav().flags, 0);
}

#[test]
fn setup_checks_the_recommended_editor_in_both_hub_and_manual_installations() {
    let (env, _dir, _rt) = test_env();
    let mut data = empty_data();
    data.unity_paths = vec![("/editor".into(), "2022.3.62f1".into(), true)];
    let mut screen = setup_with(env, data);
    assert!(!screen.recommended_installed());
    for hub in [false, true] {
        screen.settings.load.data_mut().unwrap().unity_paths[0] = (
            "/editor".into(),
            vrc_get_vpm::VRCHAT_RECOMMENDED_6000_0_UNITY.to_string(),
            hub,
        );
        assert!(screen.recommended_installed());
    }
}

#[test]
fn interrupted_progress_save_leaves_the_current_step_ready_to_retry() {
    let (env, _dir, _rt) = test_env();
    let mut screen = setup_with(env, empty_data());
    let (tx, rx) = unbounded_channel();
    screen.saving = Some(rx);
    tx.send(TaskEvent::Started).unwrap();
    drop(tx);

    assert!(matches!(
        screen.drain().as_slice(),
        [SettingsSurfaceEffect::Thrown(_)]
    ));
    assert!(!screen.saving());
    assert_eq!(screen.page(), Some(SetupPage::Appearance));
    assert_eq!(screen.nav().flags, 0);
}
