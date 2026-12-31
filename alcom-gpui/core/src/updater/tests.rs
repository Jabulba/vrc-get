/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! End-to-end test suite for the updater, built on the harness in
//! [`super::testharness`] (the mock endpoint + test keys, exposed for reuse).
//!
//! The harness exercises the full check -> download -> verify -> install-procedure
//! path against `http://127.0.0.1:<ephemeral>` (no external network). The
//! install step runs through [`RecordingInstaller`], which records the
//! invocation instead of executing it; the real per-OS procedures are
//! exercised separately against sandboxed temp directories by the
//! `*_install_*` tests.
//!
//! Platform notes:
//! - On Windows, [`super::updater_information`]'s install-mode detection
//!   requires the ALCOM Inno Setup registry entry, which never matches the
//!   sandbox executable path, so checks resolve to
//!   [`UpdaterStatus::NotUpdatable`] and the download/verify phase is only
//!   exercised on Unix hosts (see [`download_phase`]).
//! - With the `no-self-updater` feature, checks resolve to
//!   [`UpdaterStatus::UpdaterDisabled`]; [`download_phase`] gates the same way.
//! - Windows/msvc targets cannot be tested on the development host; the
//!   Windows-specific argument construction is covered by the pure
//!   [`build_updater_args`] test.

use super::testharness::*;
use super::windows::build_updater_args;
use super::*;
use std::path::PathBuf;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// Harness fixtures
// ---------------------------------------------------------------------------

/// One mock endpoint + test keys + sandbox directory per test.
struct Harness {
    server: MockUpdateServer,
    keys: TestKeys,
    temp: tempfile::TempDir,
}

impl Harness {
    fn new() -> Self {
        Self {
            server: MockUpdateServer::start(),
            keys: TestKeys::generate(),
            temp: tempfile::tempdir().unwrap(),
        }
    }

    fn payload_url(&self) -> String {
        self.server.url("/payload")
    }

    /// A manifest for the host's platform key, serving `url` with `signature`.
    fn manifest(&self, version: &str, url: &str, signature: &str, args: &[&str]) -> String {
        release_manifest(
            version,
            Some("test release notes"),
            &host_platform_key(),
            platform(url, signature, args),
        )
    }

    /// The sandbox executable path; [`super::extract_path_from_executable`]
    /// maps it to [`Harness::extract_path`] on every supported host.
    fn executable_path(&self) -> PathBuf {
        test_executable_path(self.temp.path())
    }

    fn extract_path(&self) -> PathBuf {
        test_extract_path(self.temp.path())
    }

    /// Serves `manifest_body` at `/` (and `payload` at `/payload` when given)
    /// and runs [`super::check_for_update`] against the mock endpoint.
    async fn check(
        &self,
        manifest_body: String,
        payload: Option<&[u8]>,
        executable_path: Option<PathBuf>,
    ) -> Result<Option<Update>> {
        self.check_route(
            MockResponse::Body(manifest_body.into_bytes()),
            payload,
            executable_path,
        )
        .await
    }

    async fn check_route(
        &self,
        root: MockResponse,
        payload: Option<&[u8]>,
        executable_path: Option<PathBuf>,
    ) -> Result<Option<Update>> {
        self.server.set_route("/", root);
        if let Some(payload) = payload {
            self.server
                .set_route("/payload", MockResponse::Body(payload.to_vec()));
        }

        let client = reqwest::Client::builder().build().unwrap();
        super::check_for_update(
            &client,
            Url::parse(&self.server.base_url).unwrap(),
            Version::parse(CURRENT_VERSION).unwrap(),
            APP_VERSION_HEADER,
            executable_path,
            false,
        )
        .await
    }
}

/// Prepares the download phase for `update`, swapping the test key into the
/// signing-key slot (production builds embed the release key).
///
/// Returns `None` when the download phase cannot run – on Windows (the status
/// is [`UpdaterStatus::NotUpdatable`] there, because the registry-based
/// install-mode detection never matches the sandbox) or with
/// `no-self-updater` – after asserting the expected status.
fn download_phase(update: &mut Update, keys: &TestKeys) -> Option<UpdaterInformation> {
    assert_eq!(update.updater_status, expected_test_status());
    if cfg!(any(windows, feature = "no-self-updater")) {
        let _ = keys;
        return None;
    }
    let mut info = update
        .updater
        .take()
        .expect("Updatable status must carry updater information");
    info.public_key = keys.public_key.clone();
    Some(info)
}

/// Checks `manifest` against the mock endpoint and runs the download phase,
/// asserting the expected error and that the install procedure was never
/// reached.
async fn assert_download_rejected(
    harness: &Harness,
    manifest: String,
    served_payload: Option<&[u8]>,
    is_expected: impl Fn(&Error) -> bool,
) {
    let mut update = harness
        .check(manifest, served_payload, Some(harness.executable_path()))
        .await
        .unwrap()
        .expect("an update is available");

    let Some(info) = download_phase(&mut update, &harness.keys) else {
        return; // windows / no-self-updater: the status was asserted inside
    };

    let sink = RecordingProgressSink::default();
    let installer = RecordingInstaller::default();
    let err = info
        .download_and_install(&sink, &installer)
        .await
        .expect_err("the download phase must reject this manifest/payload pair");

    assert!(is_expected(&err), "unexpected error: {err:?}");
    assert!(
        installer.calls().is_empty(),
        "a rejected payload must not reach the install procedure"
    );
}

// ---------------------------------------------------------------------------
// Recording observers for the install seam
// ---------------------------------------------------------------------------

#[derive(Default)]
struct RecordingProgressSink {
    events: Mutex<Vec<UpdateProgress>>,
}

impl UpdateProgressSink for RecordingProgressSink {
    fn on_progress(&self, progress: UpdateProgress) {
        self.events.lock().unwrap().push(progress);
    }
}

impl RecordingProgressSink {
    fn events(&self) -> Vec<UpdateProgress> {
        self.events.lock().unwrap().clone()
    }
}

#[derive(Debug, Clone)]
struct InstallRecord {
    os: InstallOs,
    bytes: Vec<u8>,
    extract_path: PathBuf,
    args: Vec<String>,
    current_install: CurrentInstallMode,
}

#[derive(Default)]
struct RecordingInstaller {
    calls: Mutex<Vec<InstallRecord>>,
}

impl UpdateInstaller for RecordingInstaller {
    fn install(&self, request: &InstallRequest<'_>) -> Result<()> {
        self.calls.lock().unwrap().push(InstallRecord {
            os: request.os,
            bytes: request.bytes.to_vec(),
            extract_path: request.extract_path.to_path_buf(),
            args: request.args.to_vec(),
            current_install: request.current_install,
        });
        Ok(())
    }
}

impl RecordingInstaller {
    fn calls(&self) -> Vec<InstallRecord> {
        self.calls.lock().unwrap().clone()
    }
}

// ---------------------------------------------------------------------------
// check_for_update against the mock endpoint
// ---------------------------------------------------------------------------

#[tokio::test]
async fn sends_per_os_headers_and_parses_release() {
    let harness = Harness::new();
    let payload = appimage_like_payload(0x11, 64);
    let signature = harness.keys.sign(&payload);
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), &signature, &[]);

    let update = harness
        .check(manifest, Some(&payload), Some(harness.executable_path()))
        .await
        .unwrap()
        .expect("999.0.0 is newer than the current version");

    assert_eq!(update.current_version, CURRENT_VERSION);
    assert_eq!(update.version, "999.0.0");
    assert_eq!(update.body.as_deref(), Some("test release notes"));
    assert_eq!(update.updater_status, expected_test_status());

    let requests = harness.server.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method(), "GET");
    assert_eq!(request.path(), "/");
    assert_eq!(request.header("accept"), Some("application/json"));
    assert_eq!(request.header("x-alcom-version"), Some(APP_VERSION_HEADER));
    assert_eq!(
        request.header("x-alcom-os"),
        Some(super::updater_os().unwrap())
    );
    assert_eq!(
        request.header("x-alcom-arch"),
        Some(super::updater_arch().unwrap())
    );
}

#[tokio::test]
async fn returns_none_on_204_no_content() {
    let harness = Harness::new();
    let update = harness
        .check_route(
            MockResponse::Status(204),
            None,
            Some(harness.executable_path()),
        )
        .await
        .unwrap();
    assert!(update.is_none());
    assert!(harness.server.requests().iter().all(|r| r.path() == "/"));
}

#[tokio::test]
async fn returns_none_when_version_is_not_newer() {
    for version in ["1.0.0", "0.9.0"] {
        let harness = Harness::new();
        let manifest = harness.manifest(version, &harness.payload_url(), "ignored", &[]);
        let update = harness
            .check(manifest, None, Some(harness.executable_path()))
            .await
            .unwrap();
        assert!(update.is_none(), "{version} must not count as an update");
        assert!(harness.server.requests().iter().all(|r| r.path() == "/"));
    }
}

#[tokio::test]
async fn fails_on_non_success_status() {
    let harness = Harness::new();
    let err = harness
        .check_route(
            MockResponse::Status(500),
            None,
            Some(harness.executable_path()),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Network(_)),
        "unexpected error: {err:?}"
    );
}

#[cfg(not(feature = "no-self-updater"))]
#[tokio::test]
async fn no_platform_when_manifest_lacks_host_platform() {
    let harness = Harness::new();
    let manifest = release_manifest(
        "999.0.0",
        None,
        "sparc-solaris",
        platform(&harness.payload_url(), "ignored", &[]),
    );
    let update = harness
        .check(manifest, None, Some(harness.executable_path()))
        .await
        .unwrap()
        .expect("an update is available");
    assert_eq!(update.updater_status, UpdaterStatus::NoPlatform);
    assert!(update.updater.is_none());
}

#[cfg(not(feature = "no-self-updater"))]
#[tokio::test]
async fn not_updatable_without_executable_path() {
    let harness = Harness::new();
    let payload = appimage_like_payload(0x11, 64);
    let signature = harness.keys.sign(&payload);
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), &signature, &[]);
    let update = harness
        .check(manifest, None, None)
        .await
        .unwrap()
        .expect("an update is available");
    assert_eq!(update.updater_status, UpdaterStatus::NotUpdatable);
    assert!(update.updater.is_none());
}

#[tokio::test]
async fn malformed_manifest_is_rejected() {
    let harness = Harness::new();
    let err = harness
        .check(
            "this is not json".to_string(),
            None,
            Some(harness.executable_path()),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Reqwest(_)),
        "unexpected error: {err:?}"
    );
}

#[tokio::test]
async fn missing_signature_field_is_rejected() {
    let harness = Harness::new();
    let payload = appimage_like_payload(0x11, 64);
    let platform = serde_json::json!({
        "url": harness.payload_url(),
        "args": [],
        // no "signature": an unsigned manifest entry must be rejected
    });
    let manifest = release_manifest("999.0.0", None, &host_platform_key(), platform);
    let err = harness
        .check(manifest, Some(&payload), Some(harness.executable_path()))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Reqwest(_)),
        "unexpected error: {err:?}"
    );
}

// ---------------------------------------------------------------------------
// download -> verify -> install-procedure path
// ---------------------------------------------------------------------------

#[tokio::test]
async fn full_path_download_verify_and_install_is_recorded() {
    let payload = appimage_like_payload(0x5A, 256);
    let harness = Harness::new();
    let signature = harness.keys.sign(&payload);
    let args = ["/S", "!peruser:/PerUser"];
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), &signature, &args);

    let mut update = harness
        .check(manifest, Some(&payload), Some(harness.executable_path()))
        .await
        .unwrap()
        .expect("an update is available");

    let Some(info) = download_phase(&mut update, &harness.keys) else {
        return; // windows / no-self-updater: the status was asserted inside
    };

    let sink = RecordingProgressSink::default();
    let installer = RecordingInstaller::default();
    info.download_and_install(&sink, &installer).await.unwrap();

    // progress: chunk events summing to the payload, completion last
    let events = sink.events();
    let received: usize = events
        .iter()
        .map(|event| match event {
            UpdateProgress::DownloadProgress { received, .. } => *received,
            UpdateProgress::DownloadComplete => 0,
        })
        .sum();
    assert_eq!(received, payload.len());
    assert_eq!(events.last(), Some(&UpdateProgress::DownloadComplete));
    for event in &events {
        if let UpdateProgress::DownloadProgress { total, .. } = event {
            assert_eq!(*total, Some(u64::try_from(payload.len()).unwrap()));
        }
    }

    // exactly one install invocation carrying the verified payload
    let calls = installer.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.os, expected_install_os());
    assert_eq!(call.bytes, payload);
    assert_eq!(call.extract_path, harness.extract_path());
    assert_eq!(call.args, args);
    assert_eq!(call.current_install, CurrentInstallMode::Unrelated);

    // the download request announced an octet-stream payload
    let download = harness
        .server
        .requests()
        .into_iter()
        .find(|request| request.path() == "/payload")
        .expect("payload download request");
    assert_eq!(download.header("accept"), Some("application/octet-stream"));
}

#[tokio::test]
async fn tampered_payload_is_rejected() {
    // the manifest signs the original payload, but the endpoint serves
    // different bytes: the minisign verification must reject the download
    let signed = appimage_like_payload(0x11, 128);
    let tampered = appimage_like_payload(0x22, 128);
    let harness = Harness::new();
    let signature = harness.keys.sign(&signed);
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), &signature, &[]);

    assert_download_rejected(&harness, manifest, Some(&tampered), |err| {
        matches!(err, Error::Signature(_))
    })
    .await;
}

#[tokio::test]
async fn unsigned_manifest_is_rejected() {
    // an empty signature field is not a valid minisign signature
    let payload = appimage_like_payload(0x11, 128);
    let harness = Harness::new();
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), "", &[]);

    assert_download_rejected(&harness, manifest, Some(&payload), |err| {
        matches!(err, Error::Signature(_))
    })
    .await;
}

#[tokio::test]
async fn invalid_base64_signature_is_rejected() {
    let payload = appimage_like_payload(0x11, 128);
    let harness = Harness::new();
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), "!!! not base64 !!!", &[]);

    assert_download_rejected(&harness, manifest, Some(&payload), |err| {
        matches!(err, Error::InvalidBase64(_))
    })
    .await;
}

#[tokio::test]
async fn signature_from_other_key_is_rejected() {
    let payload = appimage_like_payload(0x11, 128);
    let harness = Harness::new();
    let other_keys = TestKeys::generate();
    let signature = other_keys.sign(&payload);
    let manifest = harness.manifest("999.0.0", &harness.payload_url(), &signature, &[]);

    assert_download_rejected(&harness, manifest, Some(&payload), |err| {
        matches!(err, Error::Signature(_))
    })
    .await;
}

#[tokio::test]
async fn download_status_error_is_reported() {
    let payload = appimage_like_payload(0x11, 128);
    let harness = Harness::new();
    let signature = harness.keys.sign(&payload);
    // the manifest points at a path the mock endpoint does not serve
    let manifest = harness.manifest("999.0.0", &harness.server.url("/missing"), &signature, &[]);

    assert_download_rejected(
        &harness,
        manifest,
        None,
        |err| matches!(err, Error::Network(message) if message.contains("404")),
    )
    .await;
}

// ---------------------------------------------------------------------------
// Real per-OS install procedures, exercised in sandboxed temp directories
// ---------------------------------------------------------------------------

#[cfg(all(target_os = "linux", not(feature = "no-self-updater")))]
fn linux_request<'a>(bytes: &'a [u8], extract_path: &'a std::path::Path) -> InstallRequest<'a> {
    InstallRequest {
        os: InstallOs::Linux,
        bytes,
        extract_path,
        args: &[],
        current_install: CurrentInstallMode::Unrelated,
    }
}

#[cfg(all(target_os = "linux", not(feature = "no-self-updater")))]
#[test]
fn linux_install_replaces_appimage_in_place() {
    let temp = tempfile::tempdir().unwrap();
    let extract_path = temp.path().join("ALCOM_test.AppImage");
    std::fs::write(&extract_path, b"the old appimage").unwrap();
    let original_permissions = std::fs::metadata(&extract_path).unwrap().permissions();

    let payload = appimage_like_payload(0x11, 64);
    SystemInstaller
        .install(&linux_request(&payload, &extract_path))
        .unwrap();

    assert_eq!(std::fs::read(&extract_path).unwrap(), payload);
    assert_eq!(
        std::fs::metadata(&extract_path).unwrap().permissions(),
        original_permissions
    );
}

#[cfg(all(target_os = "linux", not(feature = "no-self-updater")))]
#[test]
fn linux_install_extracts_appimage_from_tar_gz() {
    let temp = tempfile::tempdir().unwrap();
    let extract_path = temp.path().join("ALCOM_test.AppImage");
    std::fs::write(&extract_path, b"the old appimage").unwrap();

    let new_appimage = appimage_like_payload(0x77, 96);
    let payload = tar_gz(&[(
        "ALCOM_test_999.0.0_x86_64.AppImage",
        new_appimage.as_slice(),
    )]);

    SystemInstaller
        .install(&linux_request(&payload, &extract_path))
        .unwrap();

    assert_eq!(std::fs::read(&extract_path).unwrap(), new_appimage);
}

#[cfg(all(target_os = "linux", not(feature = "no-self-updater")))]
#[test]
fn linux_install_rejects_payload_without_appimage() {
    let temp = tempfile::tempdir().unwrap();
    let extract_path = temp.path().join("ALCOM_test.AppImage");
    std::fs::write(&extract_path, b"the old appimage").unwrap();

    let payload = b"a payload that is neither gzip nor an AppImage".to_vec();
    let err = SystemInstaller
        .install(&linux_request(&payload, &extract_path))
        .unwrap_err();

    assert!(matches!(err, Error::BinaryNotFoundInArchive), "{err:?}");
    // the old AppImage is untouched
    assert_eq!(std::fs::read(&extract_path).unwrap(), b"the old appimage");
}

#[cfg(all(unix, not(feature = "no-self-updater")))]
#[test]
fn macos_install_extracts_bundle_on_same_filesystem() {
    let temp = tempfile::tempdir().unwrap();
    let app_path = temp.path().join("ALCOM.app");
    std::fs::create_dir_all(app_path.join("Contents")).unwrap();
    std::fs::write(app_path.join("Contents/old"), b"old content").unwrap();

    let payload = tar_gz(&[
        ("ALCOM.app/Contents/MacOS/ALCOM", b"new binary".as_slice()),
        ("ALCOM.app/Contents/Info.plist", b"<plist/>".as_slice()),
    ]);

    let request = InstallRequest {
        os: InstallOs::Darwin,
        bytes: &payload,
        extract_path: &app_path,
        args: &[],
        current_install: CurrentInstallMode::Unrelated,
    };
    SystemInstaller.install(&request).unwrap();

    // the extracted bundle replaced the old one
    assert_eq!(
        std::fs::read(app_path.join("Contents/MacOS/ALCOM")).unwrap(),
        b"new binary"
    );
    assert_eq!(
        std::fs::read(app_path.join("Contents/Info.plist")).unwrap(),
        b"<plist/>"
    );
    assert!(!app_path.join("Contents/old").exists());
}

// ---------------------------------------------------------------------------
// Windows installer argument construction (pure logic; the elevated launch
// itself needs a Windows host)
// ---------------------------------------------------------------------------

#[test]
fn build_updater_args_escapes_and_filters() {
    #[track_caller]
    fn tester(current_install_mode: CurrentInstallMode, args: &[&str], expected: &str) {
        let args = args.iter().copied().map(String::from).collect::<Vec<_>>();
        let result = build_updater_args(&args[..], current_install_mode);
        let expected_encoded = expected.encode_utf16().chain([0]).collect::<Vec<_>>();
        assert_eq!(
            result,
            expected_encoded,
            "\nleft:  {left_str:?}\nright: {right_str:?}",
            left_str = String::from_utf16_lossy(result.as_slice()),
            right_str = expected,
        );
    }

    // basic escaping test
    tester(
        CurrentInstallMode::UserInstall,
        &[r##""hello""##, r##"\"hello\""##, r##"hello\"##],
        r###""\"hello\"" "\\\"hello\\\"" "hello\\" "###,
    );

    // conditional test
    let args = &[
        "/normal",
        "!peruser:/peruser-only",
        "!machine:/machine",
        "/normal2",
        "!unknown:/unknown1",
        "!unknown2",
    ];

    tester(
        CurrentInstallMode::UserInstall,
        args,
        r##""/normal" "/peruser-only" "/normal2" "##,
    );

    tester(
        CurrentInstallMode::MachineInstall,
        args,
        r##""/normal" "/machine" "/normal2" "##,
    );
}
