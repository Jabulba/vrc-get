/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! First-run navigation and progress. Setup owns the same live form as
//! Settings, including ordered writes, validation and editor discovery.

pub mod render;

use alcom_core::config::GuiConfig;
use alcom_core::error::RustError;
use alcom_core::operations::settings::TauriUnityVersions;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, spawn_task_with_wake};
use crate::projects::listing::compare_unity_version_string;
use crate::settings::SettingsScreen;
#[cfg(test)]
use crate::settings_surface::SettingsData;
use crate::settings_surface::{SettingsGlobal, SettingsSurface, SettingsSurfaceEffect};

/// One wizard page — the old `SetupPages` enum (`config.rs`), same variant
/// names and flag values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupPage {
    Appearance,
    UnityHub,
    Unity,
    ProjectPath,
    Backups,
    SystemSetting,
}

impl SetupPage {
    /// The old `as_flag`: the bit [`SetupNav::flags`] sets when the page
    /// is finished.
    pub const fn as_flag(self) -> u32 {
        match self {
            Self::Appearance => 0x00000001,
            Self::UnityHub => 0x00000002,
            Self::ProjectPath => 0x00000004,
            Self::Backups => 0x00000008,
            Self::SystemSetting => 0x00000010,
            Self::Unity => 0x00000020,
        }
    }

    /// The old `is_finished`.
    pub const fn is_finished(self, flags: u32) -> bool {
        flags & self.as_flag() == self.as_flag()
    }

    /// The old enum variant name — the `setup:steps card:{Id}` key suffix
    /// and the debug shape.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::UnityHub => "UnityHub",
            Self::Unity => "Unity",
            Self::ProjectPath => "ProjectPath",
            Self::Backups => "Backups",
            Self::SystemSetting => "SystemSetting",
        }
    }

    /// The old `all_pages()`: every page in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Appearance,
        Self::UnityHub,
        Self::Unity,
        Self::ProjectPath,
        Self::Backups,
        Self::SystemSetting,
    ];

    /// The old `pages()`: the navigation order. The SystemSetting page only
    /// exists with deep-link support (`should_install_deep_link`).
    pub fn pages(should_install_deep_link: bool) -> Vec<Self> {
        let mut pages = vec![
            Self::Appearance,
            Self::UnityHub,
            Self::Unity,
            Self::ProjectPath,
            Self::Backups,
        ];
        if should_install_deep_link {
            pages.push(Self::SystemSetting);
        }
        pages
    }

    /// The old `migrate_setup_process_progress` (`start.rs`): the Unity page
    /// was added after the UnityHub page, so a progress that finished
    /// UnityHub without Unity counts Unity as finished too.
    pub fn migrate_setup_process_progress(flags: u32) -> u32 {
        if Self::UnityHub.is_finished(flags) && !Self::Unity.is_finished(flags) {
            flags | Self::Unity.as_flag()
        } else {
            flags
        }
    }

    /// The first page of `pages` that `flags` has not finished — the old
    /// `setupPages.find((page) => !finishedPages.includes(page))`, the
    /// wizard's startup target. `None` when every page is finished.
    pub fn first_unfinished(pages: &[Self], flags: u32) -> Option<Self> {
        pages.iter().copied().find(|page| !page.is_finished(flags))
    }
}

/// The wizard's navigation state — the old `SetupPageBase`'s derived
/// routing values. `page` is `None` on the finish view (the old
/// `pageId === null`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupNav {
    /// The navigation order (the old `globalInfo.setupPages`).
    pub pages: Vec<SetupPage>,
    /// The current page, `None` for the finish view.
    pub page: Option<SetupPage>,
    /// The finished-page flags.
    pub flags: u32,
}

impl SetupNav {
    pub(crate) fn resume(config: &GuiConfig, links: bool) -> Option<Self> {
        let pages = SetupPage::pages(links);
        let flags = config.setup_wizard_progress.unwrap_or_else(|| {
            SetupPage::migrate_setup_process_progress(config.setup_process_progress)
        });
        let page = SetupPage::first_unfinished(&pages, flags);
        // The last Continue still leaves Review pending until Open projects.
        if page.is_none() && config.setup_wizard_progress.is_none() {
            return None;
        }
        Some(Self { pages, page, flags })
    }

    /// The old `isInitialView`: no page finished yet — the welcome view.
    pub fn is_initial(&self) -> bool {
        !SetupPage::ALL
            .iter()
            .any(|page| page.is_finished(self.flags))
    }

    /// The old `currentPageIndex`: the current page's index, `-1` on the
    /// finish view (or when the page is not in the list).
    pub fn current_index(&self) -> isize {
        match self.page {
            Some(page) => self
                .pages
                .iter()
                .position(|candidate| *candidate == page)
                .map_or(-1, |index| index as isize),
            None => -1,
        }
    }

    /// The old `prevPage`: the page before the current one; on the finish
    /// view (or an unknown page) the last page. `None` for the first page
    /// — the old `setupPages[-1]` is undefined and the Back button does not
    /// render.
    pub fn prev_page(&self) -> Option<SetupPage> {
        let index = self.current_index();
        if index >= 0 {
            index
                .checked_sub(1)
                .and_then(|i| self.pages.get(i as usize).copied())
        } else {
            self.pages.last().copied()
        }
    }

    /// The old `nextPage`: `None` on the finish view (the old
    /// `"/projects"`); otherwise the first unfinished page strictly after
    /// the current index, or `None` — the finish view.
    pub fn next_page(&self) -> Option<SetupPage> {
        let page = self.page?;
        let index = self
            .pages
            .iter()
            .position(|candidate| *candidate == page)
            .map_or(0, |index| index + 1);
        self.pages[index..]
            .iter()
            .copied()
            .find(|candidate| !candidate.is_finished(self.flags))
    }

    /// The old `StepElement`'s icon pick: the active page shows the
    /// chevron, a finished page the check, and the rest the plain circle —
    /// note the old checks `active` before `finished` for the icon (a
    /// revisited finished page shows the chevron) while the color checks
    /// `finished` first.
    pub fn step_state(&self, page: SetupPage) -> StepState {
        match (self.page == Some(page), page.is_finished(self.flags)) {
            (true, true) => StepState::ActiveFinished,
            (true, false) => StepState::Active,
            (false, true) => StepState::Finished,
            (false, false) => StepState::Inactive,
        }
    }
}

/// A step-card entry's state — the old `StepElement`'s two independent
/// ternaries (icon: active first; color: finished first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    /// The current page, not finished: `text-foreground` + chevron.
    Active,
    /// The current page, finished (revisited): `text-success` color with
    /// the active chevron — the old `active ? … : finished ? …` icon order.
    ActiveFinished,
    /// Finished, not current: `text-success` + check.
    Finished,
    /// Neither: `text-foreground/50` + circle.
    Inactive,
}

pub struct SetupScreen {
    pub(crate) settings: SettingsScreen,
    pub(crate) from_settings: bool,
    nav: SetupNav,
    saving: Option<UnboundedReceiver<TaskEvent<(), ()>>>,
    // The parity renderer accepts a separate, frozen editor inventory.
    unity_versions: Option<TauriUnityVersions>,
    hub_collapsed_open: bool,
    pub(crate) bad_hostname: bool,
    pub(crate) not_found_unity: bool,
    rechecking_unity: bool,
}

impl SetupScreen {
    pub(crate) fn startup(env: AppEnv, global: SettingsGlobal) -> Option<Self> {
        let nav = SetupNav::resume(&env.config.get(), global.should_install_deep_link)?;
        let mut settings = SettingsScreen::new(env, global);
        settings.load();
        Some(Self::with_form(settings, nav, false))
    }

    pub(crate) fn from_settings(settings: SettingsScreen) -> Self {
        let links = settings.global().should_install_deep_link;
        let nav =
            SetupNav::resume(&settings.env().config.get(), links).unwrap_or_else(|| SetupNav {
                pages: SetupPage::pages(links),
                page: Some(SetupPage::Appearance),
                flags: 0,
            });
        Self::with_form(settings, nav, true)
    }

    fn with_form(settings: SettingsScreen, nav: SetupNav, from_settings: bool) -> Self {
        let bad_hostname = nav.pages.contains(&SetupPage::SystemSetting) && is_bad_hostname();
        Self {
            settings,
            nav,
            from_settings,
            bad_hostname,
            saving: None,
            unity_versions: None,
            hub_collapsed_open: false,
            not_found_unity: false,
            rechecking_unity: false,
        }
    }

    /// Construct an unloaded screen for a seeded parity capture.
    pub fn new(env: AppEnv, global: SettingsGlobal, page: SetupPage) -> Self {
        let nav = SetupNav {
            pages: SetupPage::pages(global.should_install_deep_link),
            page: Some(page),
            flags: 0,
        };
        Self::with_form(SettingsScreen::new(env, global), nav, false)
    }

    #[cfg(test)]
    pub(crate) fn seed_for_capture(
        &mut self,
        data: SettingsData,
        language: String,
        theme: String,
        page: Option<SetupPage>,
        flags: u32,
        unity_versions: Option<TauriUnityVersions>,
    ) {
        self.settings.seed_for_capture(data, language, theme);
        self.nav.page = page;
        self.nav.flags = flags;
        self.unity_versions = unity_versions;
    }

    pub fn nav(&self) -> &SetupNav {
        &self.nav
    }
    pub fn page(&self) -> Option<SetupPage> {
        self.nav.page
    }

    pub fn goto(&mut self, page: SetupPage) {
        if self.saving.is_none()
            && self.nav.pages.contains(&page)
            && page.is_finished(self.nav.flags)
        {
            self.nav.page = Some(page);
        }
    }

    pub fn back(&mut self) {
        if let Some(page) = self.nav.prev_page() {
            self.goto(page);
        }
    }

    pub(crate) fn saving(&self) -> bool {
        self.saving.is_some() || self.settings.saving_changes()
    }

    /// Persist before navigating. Keep legacy progress monotonic when
    /// replaying Setup and clear the resumable run only on Open projects.
    pub fn next(&mut self) {
        if self.saving() || self.settings.load.data().is_none() {
            return;
        }
        let env = self.settings.env();
        let config = env.config.clone();
        let progress = self.nav.page.map(|page| self.nav.flags | page.as_flag());
        let (tx, rx) = unbounded_channel();
        let future = async move {
            let mut guard = config.load_mut().await?;
            if let Some(flags) = progress {
                guard.setup_process_progress |= flags;
            }
            guard.setup_wizard_progress = progress;
            guard.save().await?;
            Ok(())
        };
        spawn_task_with_wake(
            &env.tokio,
            &tx,
            &CancelToken::new(),
            future,
            self.settings.wake_after_task(),
        );
        self.saving = Some(rx);
    }

    pub fn toggle_hub_collapsed(&mut self) {
        self.hub_collapsed_open = !self.hub_collapsed_open;
    }

    pub fn recheck_hub(&mut self) {
        self.settings.load();
    }

    pub fn recheck_unity(&mut self) {
        self.not_found_unity = false;
        self.rechecking_unity = true;
        self.settings.reload_unity_from_hub();
    }

    pub(crate) fn recommended_installed(&self) -> bool {
        let recommended = vrc_get_vpm::VRCHAT_RECOMMENDED_6000_0_UNITY.to_string();
        self.settings.load.data().is_some_and(|data| {
            data.unity_paths
                .iter()
                .any(|(_, version, _)| compare_unity_version_string(version, &recommended).is_eq())
        })
    }

    pub fn open_url(&mut self, url: String, checked: bool) -> Result<(), RustError> {
        if checked {
            open_download_url(&url)
        } else {
            alcom_core::os::open_that(&url).map_err(RustError::from)
        }
    }

    /// Queues a thrown error for the root view (the old
    /// `toastThrownError`).
    pub fn throw(&mut self, err: RustError) {
        self.settings
            .effects_mut()
            .push(SettingsSurfaceEffect::Thrown(err));
    }

    pub fn drain(&mut self) -> Vec<SettingsSurfaceEffect> {
        let mut effects = self.settings.drain();
        if self.rechecking_unity
            && !self.settings.updating_unity_paths()
            && !self.settings.refreshing()
            && !effects
                .iter()
                .any(|effect| matches!(effect, SettingsSurfaceEffect::Reload))
        {
            self.rechecking_unity = false;
            self.not_found_unity = !self.recommended_installed()
                && !effects
                    .iter()
                    .any(|effect| matches!(effect, SettingsSurfaceEffect::Thrown(_)));
        }
        if let Some(rx) = &mut self.saving {
            while let Ok(event) = rx.try_recv() {
                let TaskEvent::Finished(result) = event else {
                    continue;
                };
                self.saving = None;
                match (result, self.nav.page) {
                    (Err(err), _) => effects.push(SettingsSurfaceEffect::Thrown(err)),
                    (Ok(()), None) => effects.push(SettingsSurfaceEffect::Close),
                    (Ok(()), Some(page)) => {
                        self.nav.flags |= page.as_flag();
                        self.nav.page = self.nav.next_page();
                        if page == SetupPage::UnityHub && self.nav.page == Some(SetupPage::Unity) {
                            self.settings.reload_unity_from_hub();
                        }
                    }
                }
                break;
            }
        }
        effects
    }
}

/// Validate the localized Hub download URL before handing it to the OS.
pub(crate) fn open_download_url(url: &str) -> Result<(), RustError> {
    if !url
        .parse::<url::Url>()
        .is_ok_and(|u| alcom_core::dto::safe_url(&u))
    {
        return Err(RustError::unrecoverable_str("Bad URL or bad scheme"));
    }
    alcom_core::os::open_that(url).map_err(RustError::from)
}

/// Whether the recommended 6000.0 Unity version is installed — the old
/// `isRecommendedUnityInstalled`.
fn recommended_6000_0_installed(versions: &TauriUnityVersions) -> bool {
    versions.unity_paths.iter().any(|(_path, version, _hub)| {
        compare_unity_version_string(version, &versions.recommended_6000_0_version)
            == std::cmp::Ordering::Equal
    })
}

/// The old `util_is_bad_hostname` (`util.rs`): on Windows, whether the
/// network host name contains a non-ASCII character; elsewhere always
/// false. (The Tauri app's copy, verbatim.)
#[cfg(target_os = "windows")]
fn is_bad_hostname() -> bool {
    unsafe {
        use windows::Win32::NetworkManagement::IpHelper::{FIXED_INFO_W2KSP1, GetNetworkParams};
        let mut len = 0;
        // ignore error since expecting ERROR_BUFFER_OVERFLOW
        GetNetworkParams(None, &mut len).ok().ok();
        let memory = vec![0u8; len as usize];
        let ptr = memory.as_ptr() as *mut FIXED_INFO_W2KSP1;
        match GetNetworkParams(Some(ptr), &mut len) {
            Ok(_) => {}
            Err(err) => {
                log::error!("GetNetworkParams failed: {err}");
                return false;
            }
        }
        let info = &*ptr;
        info.HostName
            .iter()
            .take_while(|&&c| c != 0)
            .any(|&c| c < 0)
    }
}

/// Every platform but Windows reports a fine hostname (the old
/// `cfg_select!`'s `_` arm).
#[cfg(not(target_os = "windows"))]
fn is_bad_hostname() -> bool {
    false
}

#[cfg(test)]
mod tests;
