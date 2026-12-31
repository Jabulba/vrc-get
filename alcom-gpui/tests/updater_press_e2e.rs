/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The click-driven updater-dialog suite (ticket #037): the production
//! composition a "Download & Update!" press runs — fold the flow into
//! `downloading` ahead of the command, install through the service with
//! the progress seam, fold the events onto the flow, relaunch on success
//! — plus the host's failure surfacing ([`surface_install_failure`]).
//!
//! The slot problems surface their verbatim old text EXPLICITLY (no log
//! entry, as the ticket amendment requires); the updater error converts
//! exactly once through [`RustError`], whose log side effect toasts the
//! masked line — the amendment's double-toast trap is the reason this
//! suite counts toastable entries, not just messages.
//!
//! Mirrors `updater_e2e.rs`'s discipline: the #005 mock endpoint and test
//! signing keys, a recording installer, and no real installs. The log
//! contracts are observed through a recording logger — the production
//! logger is not initialized in test binaries, so the conversion's
//! `error!` side effects are only observable with one installed.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use alcom_core::error::RustError;
use alcom_core::logging::{LogEntry, LogLevel};
use alcom_core::state::GuiConfigState;
use alcom_core::updater::testharness::*;
use alcom_core::updater::{
    Error, InstallOs, InstallRequest, UpdateInstaller, UpdateProgress, UpdateProgressSink,
};
use alcom_gpui::updater::service::UpdaterService;
use alcom_gpui::updater::{
    CheckOutcome, FAILED_TO_LOAD_LATEST_RELEASE, InstallError, InstallFailure, NO_UPDATE_RESPONSE,
    UPDATE_DATA_VERSION_MISMATCH, UpdateFlow, surface_install_failure,
};
use semver::Version;
use url::Url;
use vrc_get_vpm::io::DefaultEnvironmentIo;

// ---------------------------------------------------------------------------
// Harness fixtures
// ---------------------------------------------------------------------------

/// One mock endpoint + test keys + sandbox directory per test — the
/// `updater_e2e.rs` harness, reused as-is for the press composition.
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

    /// The gui config state over the sandbox directory: the default config
    /// (stable channel).
    async fn config(&self) -> Arc<GuiConfigState> {
        let io = DefaultEnvironmentIo::new(self.temp.path().to_path_buf().into_boxed_path());
        Arc::new(GuiConfigState::new_load(&io).await.unwrap())
    }

    /// The service under test: the mock endpoint, the harness test key (the
    /// stand-in for a build whose releases are signed with it), and the
    /// sandbox executable.
    async fn service(&self) -> UpdaterService {
        UpdaterService::new(
            reqwest::Client::new(),
            self.config().await,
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

/// The press-fold + drain-fold seam: folds the core's events onto the
/// dialog's flow exactly like the view's drain task does (the production
/// `QueuedProgressSink` announces them on the channel; the drain folds
/// them here), and records every event.
struct PressProgressSink {
    flow: Mutex<UpdateFlow>,
    events: Mutex<Vec<UpdateProgress>>,
}

impl PressProgressSink {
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

impl UpdateProgressSink for PressProgressSink {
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

/// The recording logger: the test binary installs no production logger, so
/// the conversion's `error!` side effects are only observable through one.
/// The entries mirror the production pipeline's extraction —
/// [`LogEntry::new`] reads the level, the message, and the `gui_toast`
/// flag the toast rules read.
struct RecordingLogger {
    entries: Arc<Mutex<Vec<LogEntry>>>,
}

impl log::Log for RecordingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        // The toastable classes only — the updater surfaces nothing below
        // Error, and the check path's debug chatter stays out.
        metadata.level() <= log::Level::Error
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            self.entries.lock().unwrap().push(LogEntry::new(record));
        }
    }

    fn flush(&self) {}
}

static LOGGER_ENTRIES: LazyLock<Arc<Mutex<Vec<LogEntry>>>> = LazyLock::new(|| {
    let entries = Arc::new(Mutex::new(Vec::new()));
    log::set_boxed_logger(Box::new(RecordingLogger {
        entries: Arc::clone(&entries),
    }))
    .expect("the recording logger installs once per binary");
    log::set_max_level(log::LevelFilter::Error);
    entries
});

/// The entries of the recording logger — installed on first access, once
/// per binary.
fn recorded_entries() -> Arc<Mutex<Vec<LogEntry>>> {
    Arc::clone(&*LOGGER_ENTRIES)
}

/// The toastable entries among the recorded ones: Error level and no
/// explicit toast suppression (the `log_entry_event` rule's reading).
fn toastable(entries: &[LogEntry]) -> Vec<&LogEntry> {
    entries
        .iter()
        .filter(|entry| entry.level() == LogLevel::Error && entry.gui_toast().unwrap_or(true))
        .collect()
}

// ---------------------------------------------------------------------------
// The press composition
// ---------------------------------------------------------------------------

/// (a) The press composition: the confirming dialog folds into
/// `downloading` with the old placeholder progress BEFORE the command
/// runs, the install runs through the service with the progress seam, and
/// the final `DownloadComplete` event lands the flow in `relaunching` —
/// the old `CheckForUpdateMessage` state machine's end state (the view
/// then restarts the app, `util.rs:206`).
#[tokio::test]
async fn press_folds_downloading_then_reaches_relaunching() {
    let harness = UpdaterHarness::new();
    let payload = appimage_like_payload(0x91, 2048);
    harness.serve_update("999.0.0", payload.clone());
    let service = harness.service().await;

    // The settings-button check (the old `checkForUpdateAndShowResult`):
    // the dialog opens in the confirming state.
    let update = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };
    assert_eq!(update.status, expected_test_status());
    let slot_version = update.slot_version;
    let flow = UpdateFlow::open(update);
    assert!(
        matches!(flow, UpdateFlow::Confirming(_)),
        "the check must open the dialog confirming"
    );

    if cfg!(windows) {
        // A portable test executable has no matching Inno Setup registration.
        assert!(flow.start_download().is_none());
        assert_eq!(harness.server.requests().len(), 1);
        return;
    }

    // The press folds the flow into `downloading` with the old placeholder
    // progress (`CheckForUpdateMessage.tsx:48`) ahead of the command.
    let flow = flow
        .start_download()
        .expect("confirming starts the download");
    match flow {
        UpdateFlow::Downloading { progress, .. } => {
            assert_eq!(progress.downloaded, 0, "the press seeds zero bytes");
            assert_eq!(progress.total, 100, "the press seeds the old placeholder");
        }
        other => panic!("the press must fold into downloading: {other:?}"),
    }

    // The install runs with the press-fold sink standing in for the
    // view's drain; the recording installer stands in for the platform.
    let sink = PressProgressSink::new(flow);
    let installer = RecordingInstaller::default();
    service
        .install_and_upgrade(slot_version, &sink, &installer)
        .await
        .expect("the install succeeds against the #005 harness");

    let calls = installer.calls();
    assert_eq!(calls.len(), 1, "exactly one install call");
    assert_eq!(
        calls[0].bytes, payload,
        "the verified payload installs as-is"
    );

    // The events fold onto the flow: progress first, completion last.
    let events = sink.events();
    assert!(
        matches!(
            events.first(),
            Some(UpdateProgress::DownloadProgress { .. })
        ),
        "download progress must stream: {events:?}"
    );
    assert!(
        matches!(events.last(), Some(UpdateProgress::DownloadComplete)),
        "the completion event lands last: {events:?}"
    );
    let flow = sink.flow();
    assert!(
        flow.is_relaunching(),
        "the flow must be relaunching after the events fold: {flow:?}"
    );
}

/// A stale install request must leave the current dialog intact on every platform.
#[tokio::test]
async fn stale_slot_preserves_the_dialog_and_toasts_the_mismatch_text() {
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x92, 64));
    let service = harness.service().await;

    let update = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };
    let slot_version = update.slot_version;
    // A second check replaces the slot (the old query's refetch).
    let _second = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };

    assert_eq!(update.status, expected_test_status());
    let flow = UpdateFlow::open(update);
    let before = if cfg!(windows) {
        assert!(flow.clone().start_download().is_none());
        flow
    } else {
        flow.start_download()
            .expect("confirming starts the download")
    };
    let sink = PressProgressSink::new(before.clone());
    let installer = RecordingInstaller::default();
    let error = service
        .install_and_upgrade(slot_version, &sink, &installer)
        .await
        .expect_err("the stale slot version must be refused");
    assert!(
        matches!(error, InstallError::VersionMismatch),
        "unexpected error: {error:?}"
    );
    assert_eq!(sink.flow(), before);
    assert!(sink.events().is_empty());
    assert!(installer.calls().is_empty());

    // The host surfaces the verbatim old text explicitly.
    match surface_install_failure(error) {
        InstallFailure::ExplicitToast(text) => {
            assert_eq!(text, UPDATE_DATA_VERSION_MISMATCH);
        }
        InstallFailure::Masked(_) => {
            panic!("the slot problem must toast explicitly, not masked");
        }
    }
}

/// (c) The empty slot: the dialog outlived its check (the slot was never
/// filled — or was taken by another flow). The old text surfaces
/// explicitly.
#[tokio::test]
async fn empty_slot_toasts_the_no_update_response_text() {
    let harness = UpdaterHarness::new();
    let service = harness.service().await;

    let error = service
        .install_and_upgrade(
            0,
            &PressProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the empty slot must refuse");
    assert!(
        matches!(error, InstallError::NoUpdateResponse),
        "unexpected error: {error:?}"
    );
    match surface_install_failure(error) {
        InstallFailure::ExplicitToast(text) => {
            assert_eq!(text, NO_UPDATE_RESPONSE);
        }
        InstallFailure::Masked(_) => {
            panic!("the slot problem must toast explicitly, not masked");
        }
    }
}

// ---------------------------------------------------------------------------
// The failure surfacing
// ---------------------------------------------------------------------------

/// (d) The tampered payload: the signature check fails inside the core and
/// the error converts EXACTLY ONCE through [`RustError`] — the old
/// `unrecoverable_str` shape. The amendment's double-toast trap: an
/// explicit slot toast AND the conversion would toast twice where the old
/// UI showed one. The contract: exactly one toastable entry — the masked
/// line — plus the detail logged with the flag off (the log page shows
/// it; the toast never does).
#[tokio::test]
async fn signature_failure_toasts_exactly_the_masked_line() {
    let entries = recorded_entries();
    let harness = UpdaterHarness::new();
    let original = appimage_like_payload(0x93, 512);
    harness.serve_update("999.0.0", original);
    // The endpoint serves different bytes than the manifest signs.
    let tampered = appimage_like_payload(0x94, 512);
    harness
        .server
        .set_route("/payload", MockResponse::Body(tampered));
    let service = harness.service().await;

    let update = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };
    if cfg!(windows) {
        // No download phase on Windows (core suite, same gate).
        return;
    }

    let error = service
        .install_and_upgrade(
            update.slot_version,
            &PressProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the tampered payload must be rejected");
    assert!(
        matches!(error, InstallError::Updater(Error::Signature(_))),
        "unexpected error: {error:?}"
    );

    // The conversion point: the masked error IS the old text, and the
    // conversion's log side effects are the toast contract.
    match surface_install_failure(error) {
        InstallFailure::Masked(RustError::Unrecoverable { message }) => {
            assert_eq!(message, FAILED_TO_LOAD_LATEST_RELEASE);
        }
        InstallFailure::Masked(_) => {
            panic!("the updater error must convert to the unrecoverable mask");
        }
        InstallFailure::ExplicitToast(_) => {
            panic!("the updater error must not surface explicitly");
        }
    }

    let entries = entries.lock().unwrap();
    let toastable = toastable(&entries);
    let masked: Vec<&&LogEntry> = toastable
        .iter()
        .filter(|entry| entry.message() == FAILED_TO_LOAD_LATEST_RELEASE)
        .collect();
    assert_eq!(
        masked.len(),
        1,
        "exactly one toastable masked entry: {:?}",
        toastable.iter().map(|e| e.message()).collect::<Vec<_>>()
    );
    let detail: Vec<&LogEntry> = entries
        .iter()
        .filter(|entry| {
            entry.gui_toast() == Some(false) && entry.message().starts_with("updater error:")
        })
        .collect();
    assert_eq!(
        detail.len(),
        1,
        "exactly one suppressed detail entry: {:?}",
        detail.iter().map(|e| e.message()).collect::<Vec<_>>()
    );
    assert_eq!(
        toastable.len(),
        1,
        "exactly one toastable entry overall — the double-toast trap: {:?}",
        toastable.iter().map(|e| e.message()).collect::<Vec<_>>()
    );
}

/// (e) The slot shapes emit NO log entries — the amendment's explicit
/// surfacing replaces the old `unrecoverable_str` log side effect (which
/// toasted through the log pipeline). The explicit toast is the host's
/// job; the service-level contract is the absence of entries.
#[tokio::test]
async fn slot_failures_emit_no_log_entries() {
    let entries = recorded_entries();
    let harness = UpdaterHarness::new();
    harness.serve_update("999.0.0", appimage_like_payload(0x95, 64));
    let service = harness.service().await;

    // The empty shape: no check ever filled the slot.
    let error = service
        .install_and_upgrade(
            0,
            &PressProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the empty slot must refuse");
    assert!(matches!(error, InstallError::NoUpdateResponse));

    // The stale shape: a second check replaced the slot.
    let first = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };
    let _second = match service.check_for_update().await.unwrap() {
        CheckOutcome::Update(update) => update,
        CheckOutcome::Disabled | CheckOutcome::NoUpdate => panic!("an update must be available"),
    };
    let error = service
        .install_and_upgrade(
            first.slot_version,
            &PressProgressSink::new(UpdateFlow::Idle),
            &RecordingInstaller::default(),
        )
        .await
        .expect_err("the stale slot version must be refused");
    assert!(matches!(error, InstallError::VersionMismatch));

    // Neither shape emitted an entry carrying the slot texts — the old
    // GUI toasted through exactly these log lines (`util.rs:190,194`).
    let slot_entries: Vec<String> = entries
        .lock()
        .unwrap()
        .iter()
        .map(|entry| entry.message().to_string())
        .filter(|message| message == NO_UPDATE_RESPONSE || message == UPDATE_DATA_VERSION_MISMATCH)
        .collect();
    assert!(
        slot_entries.is_empty(),
        "slot failures must not log: {slot_entries:?}"
    );
}
