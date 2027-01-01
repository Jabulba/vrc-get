/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! End-to-end suite for the updater service (ticket #020): the GPUI-side
//! check / background / install orchestration driven against the #005
//! harness — the same mock endpoint and test signing keys the core suite
//! uses — through the public [`UpdaterService`] API.
//!
//! The suite covers the user-visible contracts of the shipping GUI's
//! updater commands: the dialog payload a check produces (and the slot
//! version guarding the install), the silent background check and its
//! polling loop, the stale- and empty-slot install refusals, the full
//! verified download → install procedure with the flow state machine
//! folding the progress events, and the error shapes the failure paths
//! surface.
//!
//! Platform notes mirror the core suite: on Windows the registry-based
//! install-mode detection never matches the sandbox executable, so checks
//! resolve to [`UpdaterStatus::NotUpdatable`] and the download phase is
//! only exercised on Unix hosts.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alcom_core::state::GuiConfigState;
use alcom_core::updater::testharness::*;
use alcom_core::updater::{
    Error, InstallOs, InstallRequest, UpdateInstaller, UpdateProgress, UpdateProgressSink,
};
use alcom_gpui::updater::service::{UpdaterService, run_background_checks};
use alcom_gpui::updater::{CheckOutcome, InstallError, UpdateFlow};
use semver::Version;
use url::Url;
use vrc_get_vpm::io::DefaultEnvironmentIo;

// ---------------------------------------------------------------------------
// Harness fixtures
// ---------------------------------------------------------------------------

/// One mock endpoint + test keys + sandbox directory per test — the GPUI-side
/// mirror of the core suite's `Harness`, wired into the [`UpdaterService`].
struct UpdaterHarness {
    server: MockUpdateServer,
    keys: TestKeys,
    temp: tempfile::TempDir,
}

impl UpdaterHarness {
    fn new() -> Self {
        Self {
            server: MockUpdateServer::start(),
            keys: TestKeys::generate(),
            temp: tempfile::tempdir().unwrap(),
        }
    }

    fn executable_path(&self) -> PathBuf {
        test_executable_path(self.temp.path())
    }

    fn extract_path(&self) -> PathBuf {
        test_extract_path(self.temp.path())
    }

    /// The gui config state over the sandbox directory: the default config
    /// (stable channel) unless `channel` overrides the file first.
    async fn config(&self, channel: Option<&str>) -> Arc<GuiConfigState> {
        if let Some(channel) = channel {
            let dir = self.temp.path().join("vrc-get");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("gui-config.json"),
                format!(r#"{{"releaseChannel": "{channel}"}}"#),
            )
            .unwrap();
        }
        let io = DefaultEnvironmentIo::new(self.temp.path().to_path_buf().into_boxed_path());
        Arc::new(GuiConfigState::new_load(&io).await.unwrap())
    }

    /// The service under test: the mock endpoint, the harness test key (the
    /// stand-in for a build whose releases are signed with it), and the
    /// sandbox executable.
    async fn service(&self) -> UpdaterService {
        UpdaterService::new(
            reqwest::Client::new(),
            self.config(None).await,
            Version::parse(CURRENT_VERSION).unwrap(),
            Some(self.executable_path()),
        )
        .with_test_endpoint(Url::parse(&self.server.url("/")).unwrap())
        .with_test_signing_key(self.keys.public_key.clone())
    }

    /// Serves an update manifest for `version` at `/` and `payload` at
    /// `/payload`, the manifest signing `payload` with the harness keys.
    fn serve_update(&self, version: &str, payload: Vec<u8>) {
        let signature = self.keys.sign(&payload);
        let manifest = release_manifest(
            version,
            Some("test release notes"),
            &host_platform_key(),
            platform(&self.server.url("/payload"), &signature, &[]),
        );
        self.server
            .set_route("/", MockResponse::Body(manifest.into_bytes()));
        self.server
            .set_route("/payload", MockResponse::Body(payload));
    }
}

// ---------------------------------------------------------------------------
// Recording observers
// ---------------------------------------------------------------------------

/// Records the install-procedure invocation instead of executing it.
#[derive(Default)]
struct RecordingInstaller {
    calls: Mutex<Vec<RecordedInstall>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RecordedInstall {
    os: InstallOs,
    bytes: Vec<u8>,
    extract_path: PathBuf,
    args: Vec<String>,
}

impl RecordingInstaller {
    fn calls(&self) -> Vec<RecordedInstall> {
        self.calls.lock().unwrap().clone()
    }
}

impl UpdateInstaller for RecordingInstaller {
    fn install(&self, request: &InstallRequest<'_>) -> alcom_core::updater::Result<()> {
        self.calls.lock().unwrap().push(RecordedInstall {
            os: request.os,
            bytes: request.bytes.to_vec(),
            extract_path: request.extract_path.to_path_buf(),
            args: request.args.to_vec(),
        });
        Ok(())
    }
}

/// Folds the core's progress events into an [`UpdateFlow`] exactly like the
/// shipping GUI's frontend reducer, and records every event:
/// `DownloadProgress` accumulates into the downloading state;
/// `DownloadComplete` switches it to relaunching.
struct FlowProgressSink {
    flow: Mutex<UpdateFlow>,
    events: Mutex<Vec<UpdateProgress>>,
}

impl FlowProgressSink {
    fn new(flow: UpdateFlow) -> Self {
        Self {
            flow: Mutex::new(flow),
            events: Mutex::new(Vec::new()),
        }
    }

    fn flow(&self) -> UpdateFlow {
        self.flow.lock().unwrap().clone()
    }

    fn events(&self) -> Vec<UpdateProgress> {
        self.events.lock().unwrap().clone()
    }
}

impl UpdateProgressSink for FlowProgressSink {
    fn on_progress(&self, progress: UpdateProgress) {
        {
            let mut flow = self.flow.lock().unwrap();
            match progress {
                UpdateProgress::DownloadProgress { received, total } => {
                    flow.apply_progress(received, total)
                }
                UpdateProgress::DownloadComplete => flow.mark_installed(),
            }
        }
        self.events.lock().unwrap().push(progress);
    }
}

// ---------------------------------------------------------------------------
// The check flows
// ---------------------------------------------------------------------------

/// The manual check produces the dialog payload (the shipping GUI's
/// `CheckForUpdateResponse` fields), the slot version guarding the install,
/// and sends the version headers the endpoint expects.
#[tokio::test]
async fn manual_check_produces_the_dialog_payload_and_records_the_request() {
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x11, 128));
    let service = harness.service().await;

    let outcome = service
        .check_for_update()
        .await
        .expect("the check must succeed");
    let CheckOutcome::Update(update) = outcome else {
        panic!("a newer version must be reported");
    };

    assert_eq!(update.current_version, CURRENT_VERSION);
    assert_eq!(update.latest_version, "999.0.0");
    assert_eq!(update.status, expected_test_status());
    assert_eq!(update.release_notes.as_deref(), Some("test release notes"));
    // The slot version is a process-global monotonic counter (parallel tests
    // move it); the install tests below exercise the round trip.

    // The flow opens on the update in its confirming state.
    let flow = UpdateFlow::open(update);
    assert!(matches!(flow, UpdateFlow::Confirming(_)));

    // The request the shipping command sent: the manifest endpoint, the JSON
    // accept header, and the app's own version.
    let requests = harness.server.requests();
    let check = requests
        .iter()
        .find(|request| request.path() == "/")
        .expect("the manifest request");
    assert_eq!(check.method(), "GET");
    assert_eq!(check.header("accept"), Some("application/json"));
    assert_eq!(
        check.header("x-alcom-version"),
        Some(env!("CARGO_PKG_VERSION"))
    );
}

/// An up-to-date endpoint reports [`CheckOutcome::NoUpdate`] and leaves the
/// slot empty: the install refuses it.
#[tokio::test]
async fn up_to_date_check_reports_no_update_and_leaves_the_slot_empty() {
    let harness = UpdaterHarness::new();
    harness.serve_update(CURRENT_VERSION, appimage_like_payload(0x22, 64));
    let service = harness.service().await;

    let outcome = service
        .check_for_update()
        .await
        .expect("the check must succeed");
    assert!(matches!(outcome, CheckOutcome::NoUpdate));

    let error = service
        .install_and_upgrade(
            0,
            &FlowProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the empty slot must refuse");
    assert!(matches!(error, InstallError::NoUpdateResponse));
}

/// The install refuses a stale dialog (the slot moved on to a newer check)
/// and — taking the slot before comparing, like the shipping GUI — leaves
/// nothing behind for the fresh version either.
#[tokio::test]
async fn stale_and_empty_slots_refuse_the_install() {
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x33, 64));
    let service = harness.service().await;

    let CheckOutcome::Update(first) = service.check_for_update().await.unwrap() else {
        panic!("an update must be available");
    };
    let CheckOutcome::Update(second) = service.check_for_update().await.unwrap() else {
        panic!("an update must be available");
    };
    // Two consecutive checks land on increasing versions even though the
    // counter itself is process-global.
    assert!(second.slot_version > first.slot_version);

    let dialog = UpdateFlow::open(first.clone());
    let sink = FlowProgressSink::new(dialog.clone());
    let installer = RecordingInstaller::default();

    // The stale dialog's install is refused...
    let error = service
        .install_and_upgrade(first.slot_version, &sink, &installer)
        .await
        .expect_err("the stale slot version must be refused");
    assert!(matches!(error, InstallError::VersionMismatch));
    assert!(installer.calls().is_empty());

    // ...and the refusal consumed the slot: even the fresh version finds
    // nothing (the shipping GUI's take-then-compare semantics).
    let error = service
        .install_and_upgrade(second.slot_version, &sink, &installer)
        .await
        .expect_err("the consumed slot must report empty");
    assert!(matches!(error, InstallError::NoUpdateResponse));
    assert!(installer.calls().is_empty());
    assert!(sink.events().is_empty());
    assert_eq!(sink.flow(), dialog);
}

// ---------------------------------------------------------------------------
// The install flow
// ---------------------------------------------------------------------------

/// The full flow: the verified download reports progress the flow folds in,
/// the install procedure runs with the payload and the sandbox extract path,
/// and the completion event switches the flow to relaunching.
#[tokio::test]
async fn full_install_flow_downloads_verifies_and_reaches_relaunch() {
    let harness = UpdaterHarness::new();
    let payload = appimage_like_payload(0x44, 4096);
    harness.serve_update("999.0.0", payload.clone());
    let service = harness.service().await;

    let CheckOutcome::Update(update) = service.check_for_update().await.unwrap() else {
        panic!("an update must be available");
    };
    assert_eq!(update.status, expected_test_status());
    // The restart leg of the contract: a check made after restarting as the
    // updated version (the running version is now the installed one) reports
    // no update. Platform-independent, so it runs before the Windows gate.
    let restarted = UpdaterService::new(
        reqwest::Client::new(),
        harness.config(None).await,
        Version::parse("999.0.0").unwrap(),
        Some(harness.executable_path()),
    )
    .with_test_endpoint(Url::parse(&harness.server.url("/")).unwrap())
    .with_test_signing_key(harness.keys.public_key.clone());
    assert!(matches!(
        restarted.check_for_update().await.unwrap(),
        CheckOutcome::NoUpdate
    ));
    if cfg!(windows) {
        assert!(UpdateFlow::open(update.clone()).start_download().is_none());
        // The registry-based install-mode detection never matches the
        // sandbox: no download phase on Windows (core suite, same gate).
        return;
    }

    let slot_version = update.slot_version;
    let flow = UpdateFlow::open(update)
        .start_download()
        .expect("confirming starts the download");
    assert_eq!(flow.progress().unwrap().downloaded, 0);
    let sink = FlowProgressSink::new(flow);
    let installer = RecordingInstaller::default();

    service
        .install_and_upgrade(slot_version, &sink, &installer)
        .await
        .expect("the install must succeed");

    // The install procedure ran once with the verified payload.
    let calls = installer.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].bytes, payload);
    assert_eq!(calls[0].extract_path, harness.extract_path());
    assert_eq!(calls[0].os, expected_install_os());

    // Progress: chunk events carrying the announced Content-Length (the mock
    // endpoint sends it), then the completion event.
    let events = sink.events();
    assert_eq!(
        events.last(),
        Some(&UpdateProgress::DownloadComplete),
        "the download must end with the completion event"
    );
    let received: usize = events
        .iter()
        .map(|event| match event {
            UpdateProgress::DownloadProgress { received, .. } => *received,
            UpdateProgress::DownloadComplete => 0,
        })
        .sum();
    assert_eq!(received, payload.len());
    for event in &events {
        if let UpdateProgress::DownloadProgress { total, .. } = event {
            assert_eq!(*total, Some(payload.len() as u64));
        }
    }

    // The flow reached the relaunching state (the completion event folded
    // in by the sink, like the shipping GUI's reducer).
    let flow = sink.flow();
    assert!(flow.is_relaunching());
    assert!(flow.update().is_some());
}

/// A payload the manifest does not sign is rejected by the signature
/// verification, never reaches the install procedure, and surfaces as the
/// `InstallError::Updater` signature shape.
#[tokio::test]
async fn tampered_payload_is_refused_with_the_signature_shape() {
    let harness = UpdaterHarness::new();
    let original = appimage_like_payload(0x55, 512);
    harness.serve_update("999.0.0", original);
    // The endpoint serves different bytes than the manifest signs.
    let tampered = appimage_like_payload(0x66, 512);
    harness
        .server
        .set_route("/payload", MockResponse::Body(tampered));
    let service = harness.service().await;

    let CheckOutcome::Update(update) = service.check_for_update().await.unwrap() else {
        panic!("an update must be available");
    };
    if cfg!(windows) {
        return; // no download phase on Windows (core suite, same gate)
    }
    let slot_version = update.slot_version;
    let sink = FlowProgressSink::new(UpdateFlow::Idle);
    let installer = RecordingInstaller::default();

    let error = service
        .install_and_upgrade(slot_version, &sink, &installer)
        .await
        .expect_err("the tampered payload must be rejected");
    assert!(
        matches!(error, InstallError::Updater(Error::Signature(_))),
        "unexpected error: {error:?}"
    );
    assert!(
        installer.calls().is_empty(),
        "a rejected payload must not reach the install procedure"
    );
}

// ---------------------------------------------------------------------------
// The background check and its polling loop
// ---------------------------------------------------------------------------

/// The background check returns the available version and never touches the
/// slot, so an open dialog (filled by a manual check) stays valid.
#[tokio::test]
async fn background_check_is_silent_and_never_touches_the_slot() {
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x77, 64));
    let service = harness.service().await;

    let version = service
        .check_for_update_background()
        .await
        .expect("the check must succeed");
    assert_eq!(version.as_deref(), Some("999.0.0"));

    let error = service
        .install_and_upgrade(
            0,
            &FlowProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the untouched slot must report empty");
    assert!(matches!(error, InstallError::NoUpdateResponse));
}

/// A failing endpoint fails the background check silently: the direct call
/// surfaces the error, and the polling loop delivers nothing (keeping the
/// previous state, like react-query's error semantics) while it keeps
/// polling.
#[tokio::test]
async fn background_failures_log_silently_and_deliver_nothing() {
    let harness = UpdaterHarness::new();
    harness.server.set_route("/", MockResponse::Status(500));
    let service = harness.service().await;

    let error = service
        .check_for_update_background()
        .await
        .expect_err("a 500 endpoint must fail");
    assert!(matches!(error, Error::Network(_)));

    // The polling loop: the sender stays alive (`_cancel_tx`) so only the
    // timeout ends the run; every delivered slot would be a failure
    // delivered, which the loop must never do.
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let recorder = {
        let delivered = Arc::clone(&delivered);
        move |version: Option<String>| delivered.lock().unwrap().push(version)
    };
    let elapsed = tokio::time::timeout(
        Duration::from_millis(400),
        run_background_checks(&service, Duration::from_millis(50), cancel_rx, recorder),
    )
    .await;
    assert!(
        elapsed.is_err(),
        "the loop must keep polling after a failure"
    );
    assert!(
        delivered.lock().unwrap().is_empty(),
        "failures deliver nothing"
    );
}

/// The polling loop checks one interval after the start (the old UI's query
/// fetches on the refetch interval, never on mount) and stops when the host
/// cancels it.
#[tokio::test]
async fn polling_loop_delivers_the_version_and_stops_on_cancel() {
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x88, 64));
    let service = harness.service().await;

    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let recorder = {
        let delivered = Arc::clone(&delivered);
        move |version: Option<String>| {
            delivered.lock().unwrap().push(version);
            // The first delivery cancels the loop, like the host stopping
            // the polling when the screen goes away.
            let _ = cancel_tx.send(true);
        }
    };
    // The one-second interval keeps the first tick (one interval after the
    // start) the only one before the cancel lands.
    run_background_checks(&service, Duration::from_secs(1), cancel_rx, recorder).await;

    assert_eq!(
        *delivered.lock().unwrap(),
        vec![Some("999.0.0".to_string())]
    );
}

// ---------------------------------------------------------------------------
// The endpoint and the failure shapes
// ---------------------------------------------------------------------------

/// The application shares a profile with ALCOM. Neither release channel may
/// start a request until this fork has a feed. Even on failure the proxy keeps
/// every attempt on the test machine.
#[tokio::test]
async fn unconfigured_channels_do_not_contact_a_release_server() {
    let harness = UpdaterHarness::new();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(harness.server.url("/")).unwrap())
        .build()
        .unwrap();
    for channel in ["stable", "beta"] {
        let service = UpdaterService::new(
            client.clone(),
            harness.config(Some(channel)).await,
            Version::parse(CURRENT_VERSION).unwrap(),
            Some(harness.executable_path()),
        );
        assert!(service.endpoint().is_none());
        assert!(matches!(
            service.check_for_update().await,
            Ok(CheckOutcome::Disabled)
        ));
        assert!(matches!(
            service.check_for_update_background().await,
            Ok(None)
        ));
        assert!(
            harness.server.requests().is_empty(),
            "{channel} contacted the proxy"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn disabled_updater_never_starts_a_polling_loop() {
    let harness = UpdaterHarness::new();
    let service = UpdaterService::new(
        reqwest::Client::new(),
        harness.config(None).await,
        Version::parse(CURRENT_VERSION).unwrap(),
        Some(harness.executable_path()),
    );
    let (_keep_alive, cancel) = tokio::sync::watch::channel(false);
    tokio::time::timeout(
        Duration::from_millis(100),
        run_background_checks(&service, Duration::from_secs(60), cancel, |_| {
            panic!("disabled updater reported a check")
        }),
    )
    .await
    .expect("disabled polling must return without waiting for a tick or cancellation");
}

#[tokio::test]
async fn disabled_install_is_refused_before_consulting_a_release_slot() {
    let harness = UpdaterHarness::new();
    let service = UpdaterService::new(
        reqwest::Client::new(),
        harness.config(None).await,
        Version::parse(CURRENT_VERSION).unwrap(),
        Some(harness.executable_path()),
    );
    let progress = FlowProgressSink::new(UpdateFlow::Idle);
    let installer = RecordingInstaller::default();
    let error = service
        .install_and_upgrade(1, &progress, &installer)
        .await
        .unwrap_err();
    assert!(matches!(error, InstallError::Disabled));
    assert!(progress.events().is_empty());
    assert!(installer.calls().is_empty());
}

/// A failed check surfaces the core's error shapes at the service
/// interface: the endpoint-status failure as `Error::Network`, the failed
/// send as `Error::Reqwest`.
#[tokio::test]
async fn failed_check_reports_the_network_and_send_error_shapes() {
    let harness = UpdaterHarness::new();
    harness.server.set_route("/", MockResponse::Status(500));
    let service = harness.service().await;

    let error = service
        .check_for_update()
        .await
        .expect_err("a 500 endpoint must fail");
    // The core logs the status line with the toast flag and returns it
    // verbatim as the error payload (one string feeds both).
    assert!(matches!(
        &error,
        Error::Network(payload) if payload.contains("update endpoint returned 500")
    ));

    // A failed send: the core's send failure surfaces as the Reqwest shape.
    let unreachable = UpdaterService::new(
        reqwest::Client::new(),
        harness.config(None).await,
        Version::parse(CURRENT_VERSION).unwrap(),
        Some(harness.executable_path()),
    )
    .with_test_endpoint(Url::parse("http://127.0.0.1:1/").unwrap());
    let error = unreachable
        .check_for_update()
        .await
        .expect_err("a closed port must fail the send");
    assert!(matches!(error, Error::Reqwest(_)));
}
