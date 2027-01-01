/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The installed-Unity-version list refresh (ticket #025), mirroring the
//! old GUI's `commands/environment/unity_hub.rs` (`vrc-get-gui`): the
//! singleton "update unity paths from Unity Hub" state machine its open-Unity
//! flow waits on (`environmentWaitForUnityHubUpdate`) and its re-check paths
//! trigger (`environmentUpdateUnityPathsFromUnityHub`, `lib/unity-detection.ts`
//!'s `useRecheckUnity`).
//!
//! The refresh discovers the installed editors per the configured
//! [`UnityHubAccessMethod`](crate::config::UnityHubAccessMethod) (Unity Hub's
//! config files, a headless Unity Hub call, or the Unity CLI) and merges them
//! into the VCC database, exactly like the old
//! `update_unity_paths_from_unity_hub_impl`.
//!
//! The GPUI sidebar needs the old `unity-installations-updated` event.
//! A watch channel invalidates its cached availability once per completed
//! discovery, including when no Hub is found or discovery fails. Manual
//! editor changes publish the same notification after committing. Readers
//! reload the VCC database, which also includes editors added outside Hub.
//! As in the original GUI, this does not watch the filesystem.
//!
//! One state belongs to each app environment so concurrent callers share
//! the same discovery and tests can run in isolation.

use crate::config::UnityHubAccessMethod;
use crate::state::{GuiConfigState, SettingsState};
use std::io;
use std::mem::DropGuard;
use std::sync::Arc;
use tokio::sync::{Mutex, oneshot, watch};
use vrc_get_vpm::environment::{VccDatabaseConnection, find_unity_hub};
use vrc_get_vpm::io::DefaultEnvironmentIo;
use vrc_get_vpm::{unity_cli, unity_hub};

/// The outcome of one singleton update — the old `UpdateUnityResultTiny`.
#[derive(Debug, Clone, Copy)]
enum UpdateUnityResult {
    Success,
    NoUnityHub,
    IoError,
}

/// The in-progress update's waiters — the old `UpdateUnityState`.
struct UpdateUnityState {
    waiters: Vec<oneshot::Sender<UpdateUnityResult>>,
}

impl UpdateUnityState {
    fn new() -> Self {
        Self {
            waiters: Vec::new(),
        }
    }
}

/// The shared state of the installed-version refresh: at most one update runs
/// at a time; further callers join it as waiters and receive its result. The
/// old GUI held this as a process-wide `static`
/// (`UPDATE_UNITY_PATH_SHARED_STATE`); the app environment owns one of these.
#[derive(Clone)]
pub struct UnityHubUpdateState {
    inner: Arc<Mutex<Option<UpdateUnityState>>>,
    installations: watch::Sender<()>,
}

impl UnityHubUpdateState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            installations: watch::Sender::new(()),
        }
    }

    /// Subscribe before starting discovery. Concurrent invalidations coalesce.
    pub fn installation_changes(&self) -> watch::Receiver<()> {
        self.installations.subscribe()
    }

    /// Also called when Settings commits a manual editor addition or removal.
    pub fn notify_installations_changed(&self) {
        self.installations.send_replace(());
    }

    /// Refreshes the installed-version list — the old
    /// `update_unity_paths_from_unity_hub`: the singleton run (see
    /// [`run`](Self::run)) around [`update_impl`]'s discovery and database
    /// merge. `Ok(false)` means no Unity Hub / Unity CLI was found; `Err` an
    /// I/O failure. Concurrent callers join the running update and receive
    /// its result.
    pub async fn update(
        &self,
        settings: &SettingsState,
        config: &GuiConfigState,
        io: &DefaultEnvironmentIo,
    ) -> io::Result<bool> {
        self.run(|| update_impl(settings, config, io)).await
    }

    /// A nonblocking check before a screen starts its initial read. If
    /// another caller holds the lock, take the normal wait-and-refetch path.
    pub fn is_idle(&self) -> bool {
        self.inner.try_lock().is_ok_and(|state| state.is_none())
    }

    /// Whether an update is running — the old
    /// `is_loading_from_unity_hub_in_progress`.
    pub async fn is_loading_from_unity_hub_in_progress(&self) -> bool {
        let guard = self.inner.lock().await;
        guard.is_some()
    }

    /// Waits for the in-progress update to finish — the old
    /// `wait_for_unity_path_update`. Returns at once when no update is
    /// running; there is no timeout (the old implementation had none either —
    /// a dropped sender, i.e. a panicked or cancelled runner, also returns).
    pub async fn wait_for_unity_path_update(&self) {
        let mut guard = self.inner.lock().await;
        if let Some(state) = guard.as_mut() {
            let (sender, receiver) = oneshot::channel();
            state.waiters.push(sender);
            drop(guard);
            receiver.await.ok();
        }
    }

    /// The singleton state machine — the old `update_unity_paths_from_unity_hub`
    /// loop: at most one runner runs at a time; a further caller pushes
    /// itself among the waiters and receives the runner's result. A waiter
    /// whose sender is dropped (the runner panicked or was canceled) retries
    /// as the next runner — the old join branch's `Err(_) => continue`.
    async fn run<F, Fut>(&self, runner: F) -> io::Result<bool>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = io::Result<bool>> + Send,
    {
        loop {
            let mut guard = self.inner.lock().await;
            if let Some(state) = guard.as_mut() {
                log::debug!(
                    "update unity paths requested but already updating, waiting for it to finish"
                );
                let (sender, receiver) = oneshot::channel();
                state.waiters.push(sender);
                drop(guard);
                match receiver.await {
                    Ok(UpdateUnityResult::Success) => return Ok(true),
                    Ok(UpdateUnityResult::NoUnityHub) => return Ok(false),
                    Ok(UpdateUnityResult::IoError) => {
                        return Err(io::Error::other("io error"));
                    }
                    Err(_) => {
                        log::debug!("previous update failed with panic or was canceled, retrying");
                        continue;
                    }
                }
            }

            // Claim the singleton and run the discovery.
            *guard = Some(UpdateUnityState::new());
            drop(guard);

            // The old "release lock on panic" DropGuard: when the runner
            // panics — or its task is cancelled and dropped — clear the
            // singleton so the registered waiters unblock (their senders
            // drop with the state) and the joiners retry as the next
            // runner. The old GUI spawned the cleanup on its tokio runtime;
            // a task on another executor has no runtime handle, so fall
            // back to a try-lock clear there.
            let inner = Arc::clone(&self.inner);
            let panic_guard = DropGuard::new((), move |()| {
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let mut guard = inner.lock().await;
                        *guard = None;
                    });
                } else if let Ok(mut guard) = inner.try_lock() {
                    *guard = None;
                }
            });

            let result = runner().await;

            let tiny = match &result {
                Ok(true) => UpdateUnityResult::Success,
                Ok(false) => UpdateUnityResult::NoUnityHub,
                Err(_) => UpdateUnityResult::IoError,
            };

            DropGuard::dismiss(panic_guard);

            let mut guard = self.inner.lock().await;
            let state = guard.take();
            drop(guard);

            let state = state.expect("only a panicked runner clears the singleton state first");
            for sender in state.waiters {
                sender.send(tiny).ok();
            }
            self.notify_installations_changed();
            return result;
        }
    }
}

/// The old `update_unity_paths_from_unity_hub_impl`: discovers the installed
/// editors per the configured access method and merges them into the VCC
/// database. `Ok(false)` — no Unity Hub / Unity CLI found (the old
/// `NoUnityHub`).
async fn update_impl(
    settings: &SettingsState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
) -> io::Result<bool> {
    let paths_from_hub = match config.get().unity_hub_access_method {
        UnityHubAccessMethod::ReadConfig => unity_hub::load_unity_by_loading_unity_hub_files()
            .await?
            .into_iter()
            .map(|x| (x.version, x.path))
            .collect::<Vec<_>>(),
        UnityHubAccessMethod::CallHub => {
            let unity_hub_path = {
                let mut settings = settings.load_mut(io).await?;
                let Some(unity_hub_path) = find_unity_hub(&mut settings, io).await? else {
                    settings.save().await?;
                    return Ok(false);
                };
                settings.save().await?;
                unity_hub_path
            };
            unity_hub::load_unity_by_calling_unity_hub(unity_hub_path.as_ref()).await?
        }
        UnityHubAccessMethod::CallCli => {
            let Some(unity_cli_path) =
                crate::operations::settings::unity_cli_path(config, io).await?
            else {
                return Ok(false);
            };
            unity_cli::load_unity_by_calling_unity_cli(unity_cli_path.as_ref()).await?
        }
    };

    {
        let _write = crate::state::database_write(io).await?;
        let mut connection = VccDatabaseConnection::connect(io).await?;

        connection
            .update_unity_from_unity_hub_and_fs(&paths_from_hub, io)
            .await?;

        connection.save(io).await?;
    }

    Ok(true)
}

impl Default for UnityHubUpdateState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Polls until `cond` holds (or the 5s deadline fails the test) — the
    /// state machine's registration points are internal, so the tests
    /// synchronize on them directly rather than racing the scheduler.
    async fn poll_until(cond: impl AsyncFn() -> bool) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while !cond().await {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the state machine never reached the expected point"
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// The idle state: no update in progress, so a waiter returns at once
    /// (the old `wait_for_unity_path_update`'s `None` branch).
    #[tokio::test]
    async fn idle_state_reports_no_loading_and_wait_returns_at_once() {
        let state = UnityHubUpdateState::new();
        assert!(!state.is_loading_from_unity_hub_in_progress().await);
        state.wait_for_unity_path_update().await;
    }

    #[tokio::test]
    async fn subscribers_recheck_after_discovery_and_manual_edits() {
        let state = UnityHubUpdateState::new();
        let mut changes = state.installation_changes();
        assert!(!changes.has_changed().unwrap());
        for outcome in [
            Ok(true),
            Ok(false),
            Err(io::Error::other("discovery failed")),
        ] {
            let _ = state.run(|| async { outcome }).await;
            assert!(changes.has_changed().unwrap());
            changes.borrow_and_update();
        }
        state.clone().notify_installations_changed();
        assert!(changes.has_changed().unwrap());
    }

    /// The singleton contract — the old `update_unity_paths_from_unity_hub`'s
    /// join branch: while one update runs, a further caller does not run its
    /// own discovery; it waits for the running one and receives its result.
    #[tokio::test]
    async fn concurrent_callers_join_the_running_update_and_share_its_result() {
        let state = Arc::new(UnityHubUpdateState::new());
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        // The running update: claims the singleton, then blocks on `release`.
        let runner_state = Arc::clone(&state);
        let runner = tokio::spawn(async move {
            runner_state
                .run(|| async {
                    let _ = release_rx.await;
                    Ok(true)
                })
                .await
        });
        // The runner is in progress: loading reports true…
        poll_until(|| state.is_loading_from_unity_hub_in_progress()).await;

        // …and a second caller joins instead of running its own discovery.
        let joiner_state = Arc::clone(&state);
        let joiner = tokio::spawn(async move {
            joiner_state
                .run(|| async { panic!("the joiner must never run the discovery") })
                .await
        });
        poll_until(|| async {
            state
                .inner
                .lock()
                .await
                .as_ref()
                .is_some_and(|s| !s.waiters.is_empty())
        })
        .await;

        // Releasing the runner settles both: the joiner receives the result.
        release_tx.send(()).unwrap();
        assert!(runner.await.unwrap().unwrap());
        assert!(joiner.await.unwrap().unwrap());
        assert!(!state.is_loading_from_unity_hub_in_progress().await);
    }

    /// The waiter contract — the old open-Unity flow's
    /// `environmentWaitForUnityHubUpdate`: a waiter registered while an
    /// update runs stays blocked until the update finishes, then returns.
    #[tokio::test]
    async fn waiters_block_while_an_update_runs_and_return_when_it_finishes() {
        let state = Arc::new(UnityHubUpdateState::new());
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        let runner_state = Arc::clone(&state);
        let runner = tokio::spawn(async move {
            runner_state
                .run(|| async {
                    let _ = release_rx.await;
                    Ok(true)
                })
                .await
        });
        poll_until(|| state.is_loading_from_unity_hub_in_progress()).await;

        let waiter_state = Arc::clone(&state);
        let waiter = tokio::spawn(async move { waiter_state.wait_for_unity_path_update().await });
        poll_until(|| async {
            state
                .inner
                .lock()
                .await
                .as_ref()
                .is_some_and(|s| !s.waiters.is_empty())
        })
        .await;

        // The update has not finished: the waiter is still blocked.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!waiter.is_finished());

        release_tx.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), waiter)
            .await
            .expect("the waiter unblocks when the update finishes")
            .unwrap();
        runner.await.unwrap().unwrap();
    }

    /// A panicking runner must not wedge the state machine — the old GUI's
    /// "release lock on panic" DropGuard: the singleton state clears, the
    /// registered waiters unblock (their senders drop), and a joiner retries
    /// as the next runner instead of hanging.
    #[tokio::test]
    async fn panicking_runner_releases_the_state_and_joiners_retry() {
        let state = Arc::new(UnityHubUpdateState::new());
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        // The running update: claims the singleton, then panics on release.
        let runner_state = Arc::clone(&state);
        let runner = tokio::spawn(async move {
            runner_state
                .run(|| async {
                    let _ = release_rx.await;
                    panic!("the discovery crashed")
                })
                .await
        });
        poll_until(|| state.is_loading_from_unity_hub_in_progress()).await;

        // A waiter and a joiner both register before the panic lands.
        let waiter_state = Arc::clone(&state);
        let waiter = tokio::spawn(async move { waiter_state.wait_for_unity_path_update().await });
        let joiner_state = Arc::clone(&state);
        let joiner = tokio::spawn(async move { joiner_state.run(|| async { Ok(false) }).await });
        poll_until(|| async {
            state
                .inner
                .lock()
                .await
                .as_ref()
                .is_some_and(|s| s.waiters.len() >= 2)
        })
        .await;

        // Releasing makes the runner panic: the guard clears the singleton,
        // the waiters' senders drop, and the joiner retries as the runner.
        release_tx.send(()).unwrap();
        assert!(
            runner.await.unwrap_err().is_panic(),
            "the runner task surfaces the panic"
        );
        tokio::time::timeout(std::time::Duration::from_secs(5), waiter)
            .await
            .expect("the panic releases the registered waiters")
            .unwrap();
        let retried = tokio::time::timeout(std::time::Duration::from_secs(5), joiner)
            .await
            .expect("the joiner retries as the next runner")
            .unwrap()
            .unwrap();
        assert!(!retried, "the retried runner's own result");
        assert!(!state.is_loading_from_unity_hub_in_progress().await);
    }

    /// End-to-end — the old `update_unity_paths_from_unity_hub`'s CallHub
    /// path: the configured Unity Hub runs headlessly, the reported editors
    /// merge into the VCC database, and a concurrent caller joins the same
    /// run. The fake hub is a script gated on a sentinel file so the test
    /// controls when the update finishes. (unix: the fake hub is an
    /// executable script.)
    #[cfg(unix)]
    #[tokio::test]
    async fn call_hub_update_merges_the_discovered_versions_into_the_database() {
        use crate::operations::settings::get_unity_versions;
        use crate::operations::test_util::temp_env;
        use std::os::unix::fs::PermissionsExt;

        let (_dir, io) = temp_env();
        let settings = Arc::new(SettingsState::new());
        let config = Arc::new(GuiConfigState::new_load(&io).await.unwrap());

        // The fake hub: waits for the sentinel, then reports one China
        // editor in the headless hub's `installed at` output format.
        let hub_dir = tempfile::tempdir().unwrap();
        let hub_path = hub_dir.path().join("fake-hub");
        let sentinel = hub_dir.path().join("sentinel");
        std::fs::write(
            &hub_path,
            format!(
                "#!/bin/sh\nwhile [ ! -f {} ]; do sleep 0.02; done\necho '2022.3.62f1c1 (x86_64) installed at /opt/unity/2022.3.62f1c1'\n",
                sentinel.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&hub_path, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Point the settings at the fake hub; switch the access method.
        {
            let mut settings = settings.load_mut(&io).await.unwrap();
            settings.set_unity_hub_path(hub_path.to_str().unwrap());
            settings.save().await.unwrap();
        }
        {
            let mut config = config.load_mut().await.unwrap();
            config.unity_hub_access_method = UnityHubAccessMethod::CallHub;
            config.save().await.unwrap();
        }

        let state = Arc::new(UnityHubUpdateState::new());
        let update_state = Arc::clone(&state);
        let update_settings = Arc::clone(&settings);
        let update_config = Arc::clone(&config);
        let update_io = io.clone();
        let update = tokio::spawn(async move {
            update_state
                .update(&update_settings, &update_config, &update_io)
                .await
        });
        poll_until(|| state.is_loading_from_unity_hub_in_progress()).await;

        // A concurrent caller joins the running update.
        let joiner_state = Arc::clone(&state);
        let joiner_settings = Arc::clone(&settings);
        let joiner_config = Arc::clone(&config);
        let joiner_io = io.clone();
        let joiner = tokio::spawn(async move {
            joiner_state
                .update(&joiner_settings, &joiner_config, &joiner_io)
                .await
        });
        poll_until(|| async {
            state
                .inner
                .lock()
                .await
                .as_ref()
                .is_some_and(|s| !s.waiters.is_empty())
        })
        .await;

        // Let the fake hub report; both callers see the success.
        std::fs::write(&sentinel, b"").unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(10), update)
                .await
                .expect("the update settles")
                .unwrap()
                .unwrap()
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(10), joiner)
                .await
                .expect("the joiner settles")
                .unwrap()
                .unwrap()
        );

        // The discovered editor merged into the database.
        let versions = get_unity_versions(&io).await.unwrap();
        assert_eq!(
            versions.unity_paths,
            vec![(
                "/opt/unity/2022.3.62f1c1".to_string(),
                "2022.3.62f1c1".to_string(),
                true
            )]
        );
    }
}
