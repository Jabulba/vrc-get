/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The updater orchestration: the check, background-check, and install
//! services plus the background polling loop.
//!
//! The shipping GUI's three updater commands map one-to-one onto the
//! service methods (see `vrc-get-gui/src/commands/util.rs` and its
//! `src/updater.rs` Tauri glue):
//!
//! - [`UpdaterService::check_for_update`] — the manual and startup check
//!   (the two call sites differ only in whether an up-to-date result toasts,
//!   which is the host's decision); stores the result in the versioned
//!   [`UpdaterState`] slot and returns the [`CheckOutcome`].
//! - [`UpdaterService::check_for_update_background`] — the silent periodic
//!   check: never reports failures to the user and never touches the slot,
//!   so an open dialog stays valid.
//! - [`UpdaterService::install_and_upgrade`] — takes the slot, refuses a
//!   stale dialog (version mismatch), and runs the core's verified
//!   download + install through the injectable progress/installer seams.
//!
//! Failures are *not* toasted here: the service returns the error shapes,
//! and the host surfaces them through the shipping GUI's log-toast
//! mechanism — the `RustError` conversion in `alcom_core::error` logs the
//! detail with the toast flag off and the masked
//! [`super::FAILED_TO_LOAD_LATEST_RELEASE`], which the log mechanism toasts.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alcom_core::error::RustError;
use alcom_core::state::{GuiConfigState, UpdaterState};
use alcom_core::updater::{self, UpdateInstaller, UpdateProgressSink};
use url::Url;

use super::AvailableUpdate;
use crate::app::AppEnv;

/// The background check cadence: the shipping GUI's react-query
/// `refetchInterval` (`CHECK_INTERVAL_MS` in `lib/check-for-update.ts`) —
/// six hours, checked on mount and then on every interval tick.
pub const BACKGROUND_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// The result of an update check.
///
/// The manual check's host toasts the shipped "No updates available." on
/// [`CheckOutcome::NoUpdate`]; the startup check stays silent on the same
/// result (the shipping GUI's two call sites share the command and differ
/// only in that toast).
#[derive(Debug)]
pub enum CheckOutcome {
    /// No release feed is configured. No request was made.
    Disabled,
    /// The endpoint reported no newer version.
    NoUpdate,
    /// An update is available; the slot version guards the install.
    Update(AvailableUpdate),
}

/// Why an install failed. The user-visible text of each shape is the one
/// the shipping GUI's `util_install_and_upgrade` surfaces: the slot
/// problems verbatim ([`super::NO_UPDATE_RESPONSE`],
/// [`super::UPDATE_DATA_VERSION_MISMATCH`]) and the updater error masked
/// behind [`super::FAILED_TO_LOAD_LATEST_RELEASE`].
#[derive(Debug)]
pub enum InstallError {
    /// This build has no application update feed.
    Disabled,
    /// The slot was empty: the dialog outlived the check that filled it.
    NoUpdateResponse,
    /// The slot no longer holds the update the dialog was opened for
    /// (another check replaced it).
    VersionMismatch,
    /// The verified download or the install procedure failed; the detail is
    /// logged with the toast flag off by the core, and the user only ever
    /// sees [`super::FAILED_TO_LOAD_LATEST_RELEASE`].
    Updater(updater::Error),
}

/// How the host surfaces an install failure — the single conversion point
/// that keeps the old GUI's exactly-one-toast-per-failure contract (the
/// #038 amendment's double-toast trap): each shape is routed once, and
/// the masked shape's toast rides the [`RustError`] conversion's own log
/// side effect instead of an explicit toast on top.
#[derive(Debug)]
pub enum InstallFailure {
    /// The slot problem's verbatim text, pushed as an explicit error toast.
    /// The old GUI reached the toast through `unrecoverable_str`'s default-flag
    /// log (`util.rs:190,194`); the new service does not log slot problems,
    /// so the host toasts the constant itself.
    ExplicitToast(&'static str),
    /// The updater error, converted once via [`RustError::from`] — the
    /// conversion logs the detail with the toast flag off and the masked
    /// [`super::FAILED_TO_LOAD_LATEST_RELEASE`] with the default flag, so the
    /// log pipeline toasts exactly the masked line and nothing else.
    Masked(RustError),
}

/// Folds an [`InstallError`] into its user-visible surfacing — the shipping
/// GUI's `util_install_and_upgrade` error paths (`util.rs:188-203`).
pub fn surface_install_failure(error: InstallError) -> InstallFailure {
    match error {
        InstallError::Disabled => {
            InstallFailure::ExplicitToast("App updates are disabled in this build.")
        }
        InstallError::NoUpdateResponse => InstallFailure::ExplicitToast(super::NO_UPDATE_RESPONSE),
        InstallError::VersionMismatch => {
            InstallFailure::ExplicitToast(super::UPDATE_DATA_VERSION_MISMATCH)
        }
        InstallError::Updater(error) => InstallFailure::Masked(RustError::from(error)),
    }
}

// This fork has no release feed or signing key yet. Never inherit the
// upstream URLs (including their environment override) from the shared profile.
const BUILT_IN_FEEDS: Option<ReleaseFeeds> = None;

struct ReleaseFeeds {
    stable: Url,
    beta: Url,
}

/// The selected channel only chooses between this build's own feeds.
pub struct UpdaterService {
    http: reqwest::Client,
    config: Arc<GuiConfigState>,
    updater_state: Arc<UpdaterState>,
    current_version: semver::Version,
    executable_path: Option<PathBuf>,
    feeds: Option<ReleaseFeeds>,
    test_signing_key: Option<String>,
}

impl UpdaterService {
    /// Settings and the macOS installer helper must follow the same policy,
    /// even before an application window or profile exists.
    pub fn has_built_in_feeds() -> bool {
        BUILT_IN_FEEDS.is_some()
    }

    /// The production construction: the app's shared HTTP client and gui
    /// config, the app's own version, and the running executable (the
    /// AppImage on Linux, the binary elsewhere).
    pub fn from_app_env(env: &AppEnv) -> Self {
        Self::new(
            env.http.clone(),
            env.config.clone(),
            semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("the crate version is a valid semver version"),
            Self::production_executable_path(),
        )
    }

    /// The explicit construction the tests use.
    pub fn new(
        http: reqwest::Client,
        config: Arc<GuiConfigState>,
        current_version: semver::Version,
        executable_path: Option<PathBuf>,
    ) -> Self {
        Self {
            http,
            config,
            updater_state: Arc::new(UpdaterState::new()),
            current_version,
            executable_path,
            feeds: BUILT_IN_FEEDS,
            test_signing_key: None,
        }
    }

    /// Opt in to the local updater harness. Never used by application startup.
    pub fn with_test_endpoint(mut self, endpoint: Url) -> Self {
        assert!(endpoint.scheme() == "http" && endpoint.host_str() == Some("127.0.0.1"));
        self.feeds = Some(ReleaseFeeds {
            stable: endpoint.clone(),
            beta: endpoint,
        });
        self
    }

    /// Verifies downloads against the harness test key instead of the
    /// production release key — the E2E suite's stand-in for a build whose
    /// releases are signed with the test key (see
    /// [`alcom_core::updater::testharness::TestKeys`]).
    pub fn with_test_signing_key(mut self, public_key: String) -> Self {
        self.test_signing_key = Some(public_key);
        self
    }

    pub fn enabled(&self) -> bool {
        self.feeds.is_some()
    }

    pub fn endpoint(&self) -> Option<&Url> {
        self.endpoint_for(self.config.get().release_channel == "stable")
    }

    fn endpoint_for(&self, stable: bool) -> Option<&Url> {
        let feeds = self.feeds.as_ref()?;
        Some(if stable { &feeds.stable } else { &feeds.beta })
    }

    /// Runs an update check with failures reported to the user (the shipping
    /// GUI's `util_check_for_update`: `gui_toast = true`).
    ///
    /// An available update lands in the versioned slot and comes back as
    /// [`CheckOutcome::Update`] carrying the slot version the install
    /// requires; no newer version is [`CheckOutcome::NoUpdate`].
    pub async fn check_for_update(&self) -> Result<CheckOutcome, updater::Error> {
        let update = self
            .fetch(self.config.get().release_channel == "stable", true)
            .await?;
        Ok(self.stage(update))
    }

    /// Stage only the result of a still-open check. Dismissing a slow check
    /// must never replace the install slot behind a newer offer.
    pub(crate) async fn fetch(
        &self,
        stable: bool,
        report_errors: bool,
    ) -> Result<Option<updater::Update>, updater::Error> {
        let Some(endpoint) = self.endpoint_for(stable) else {
            return Ok(None);
        };
        updater::check_for_update(
            &self.http,
            endpoint.clone(),
            self.current_version.clone(),
            env!("CARGO_PKG_VERSION"),
            self.executable_path.clone(),
            report_errors,
        )
        .await
    }

    pub(crate) fn stage(&self, update: Option<updater::Update>) -> CheckOutcome {
        if !self.enabled() {
            return CheckOutcome::Disabled;
        }
        let Some(mut update) = update else {
            return CheckOutcome::NoUpdate;
        };
        if let Some(test_key) = &self.test_signing_key {
            updater::use_test_signing_key(&mut update, test_key);
        }
        let slot_version = self.updater_state.set(update.clone());
        CheckOutcome::Update(AvailableUpdate::from_update(update, slot_version))
    }

    /// Runs the silent background check (the shipping GUI's
    /// `util_check_for_update_background`): failures are never reported to
    /// the user, and the slot is untouched so an open dialog stays valid.
    ///
    /// Returns the available version's string when an update exists, `None`
    /// when up to date. Failures come back as the error (the polling loop
    /// logs them with the toast flag off and keeps the previous state, like
    /// react-query's error semantics).
    pub async fn check_for_update_background(&self) -> Result<Option<String>, updater::Error> {
        let update = self
            .fetch(self.config.get().release_channel == "stable", false)
            .await?;
        Ok(update.map(|update| update.version))
    }

    /// Installs the update the dialog was opened for, mirroring the shipping
    /// GUI's `util_install_and_upgrade`:
    ///
    /// 1. take the versioned slot — empty means the dialog outlived its
    ///    check ([`InstallError::NoUpdateResponse`]);
    /// 2. refuse a stale dialog — the slot moved on
    ///    ([`InstallError::VersionMismatch`]);
    /// 3. run the verified download and the install procedure through the
    ///    injected seams; the host restarts the app once this returns `Ok`
    ///    (the shipping GUI calls `app_handle.restart()` right there).
    ///
    /// Progress events flow through `progress` (the host folds them into the
    /// [`super::UpdateFlow`]); the install procedure itself is `installer`
    /// (production: [`updater::SystemInstaller`], tests: a recording double).
    pub async fn install_and_upgrade(
        &self,
        slot_version: u32,
        progress: &dyn UpdateProgressSink,
        installer: &dyn UpdateInstaller,
    ) -> Result<(), InstallError> {
        if !self.enabled() {
            return Err(InstallError::Disabled);
        }
        let Some(response) = self.updater_state.take() else {
            return Err(InstallError::NoUpdateResponse);
        };
        if response.version() != slot_version {
            return Err(InstallError::VersionMismatch);
        }
        let mut update = response.into_data();
        if let Some(test_key) = &self.test_signing_key {
            updater::use_test_signing_key(&mut update, test_key);
        }
        // The dialog only offers the install for Updatable statuses, and the
        // core only carries updater information for those: the old GUI
        // `unwrap()`s here, and so does the flow's contract.
        let info = update
            .updater
            .expect("an updatable installation carries the updater information");
        info.download_and_install(progress, installer)
            .await
            .map_err(InstallError::Updater)
    }

    /// The path the updater should replace: the AppImage on Linux (running
    /// outside an AppImage there, the package manager owns updates and no
    /// path is passed — the core then reports `NotUpdatable`), the running
    /// executable elsewhere. Mirrors the old GUI's `current_executable_path`.
    pub fn production_executable_path() -> Option<PathBuf> {
        if cfg!(target_os = "linux") {
            std::env::var_os("APPIMAGE").map(PathBuf::from)
        } else {
            std::env::current_exe().ok()
        }
    }
}

/// The background polling loop: checks every `interval` starting one interval
/// after the start, delivering each result to `on_check` and stopping when
/// `cancel` fires.
///
/// The shipping GUI's background query does not fetch on mount (`initialData`
/// plus `staleTime: Infinity`): its first fetch lands one `CHECK_INTERVAL_MS`
/// (six hours) after startup, and the startup check is the separate manual
/// command the host wires. A failed check is logged with the toast flag off
/// and delivers nothing, so the previous state (the sidebar's "Update ALCOM"
/// button) survives errors exactly like react-query's error semantics keep
/// the previous data. The old UI additionally disables the query in dev
/// builds (`enabled: !DEV`); the host makes the same call when it wires the
/// loop.
pub async fn run_background_checks<F>(
    service: &UpdaterService,
    interval: Duration,
    mut cancel: tokio::sync::watch::Receiver<bool>,
    mut on_check: F,
) where
    F: FnMut(Option<String>) + Send,
{
    if !service.enabled() {
        return;
    }
    // One interval of silence before the first check: the old UI's query
    // fetches on the refetch interval, never on mount.
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                match service.check_for_update_background().await {
                    Ok(version) => on_check(version),
                    Err(e) => {
                        // The shipping command's failure line: logged with
                        // the toast flag off, never surfaced to the user.
                        log::error!(gui_toast = false; "background update check failed: {e}");
                    }
                }
            }
            changed = cancel.changed() => match changed {
                Ok(()) => {
                    if *cancel.borrow() {
                        break;
                    }
                }
                // The sender is gone: nothing can cancel or restart the
                // loop; stop polling.
                Err(_) => break,
            },
        }
    }
}
