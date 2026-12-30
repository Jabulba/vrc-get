/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Updater module
//!
//! This module reimplements the auto-update logic previously provided by
//! tauri-plugin-updater in order to fix several issues:
//! - macOS: Extract to a directory on the same filesystem as the app bundle to
//!   avoid cross-device rename errors when the app is installed on a non-default
//!   volume.
//! - Windows: Support custom installer types beyond NSIS and run them in a way
//!   that correctly triggers UAC elevation.
//! - Check-for-update-only mode: Because checking and installing are separate
//!   functions, callers can check without installing (useful when ALCOM is
//!   managed by a package manager).
//!
//! This is based heavily on the tauri-plugin-updater source code.
//!
//! The API is UI-agnostic: no Tauri (or any other GUI framework) type appears
//! here. Callers supply the HTTP client, the current version and the executable
//! path to [`check_for_update`]; download progress flows through an
//! [`UpdateProgressSink`], and the per-OS install procedure is delegated to an
//! [`UpdateInstaller`]: [`SystemInstaller`] executes the real OS operations,
//! while tests can substitute a recording installer and observe the
//! install-procedure path without executing it. See `src/updater/tests.rs` for
//! the mock-endpoint + test-signing-key harness.

pub mod common;

#[cfg(any(test, feature = "test-harness"))]
pub mod testharness;

mod linux;
// `pub` for the GUI: its `main.rs` calls `try_run_updater_helper` (macOS-only)
// as the entry point of the elevated-installer helper process.
pub mod macos;
mod unix;
mod windows;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use common::verify_signature;
use common::{PUBLIC_KEY, ReleaseManifestPlatform, RemoteRelease, VerifySignatureError};
use futures::StreamExt as _;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{StatusCode, header};
use semver::Version;
use url::Url;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum Error {
    FailedToDetermineExtractPath,
    BinaryNotFoundInArchive,
    TempDirNotOnSameMountPoint,
    Network(String),
    Signature(String),
    SignatureUtf8(String),
    InvalidBase64(base64::DecodeError),
    Json(serde_json::Error),
    Io(std::io::Error),
    Reqwest(reqwest::Error),
    Url(url::ParseError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FailedToDetermineExtractPath => {
                write!(f, "failed to determine extract path")
            }
            Self::BinaryNotFoundInArchive => write!(f, "binary not found in archive"),
            Self::TempDirNotOnSameMountPoint => {
                write!(f, "temp dir not on same mount point")
            }
            Self::Network(s) => write!(f, "network error: {s}"),
            Self::Signature(s) => write!(f, "signature error: {s}"),
            Self::SignatureUtf8(s) => write!(f, "signature utf8 error: {s}"),
            Self::InvalidBase64(e) => write!(f, "base64 decode error: {e}"),
            Self::Json(e) => write!(f, "json error: {e}"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::Reqwest(e) => write!(f, "reqwest error: {e}"),
            Self::Url(e) => write!(f, "url parse error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<base64::DecodeError> for Error {
    fn from(e: base64::DecodeError) -> Self {
        Self::InvalidBase64(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Reqwest(e)
    }
}

impl From<url::ParseError> for Error {
    fn from(e: url::ParseError) -> Self {
        Self::Url(e)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

// ---------------------------------------------------------------------------
// OS / arch helpers  (always compiled for all targets – use cfg!())
// ---------------------------------------------------------------------------

fn updater_os() -> Option<&'static str> {
    if cfg!(target_os = "linux") {
        Some("linux")
    } else if cfg!(target_os = "macos") {
        Some("darwin")
    } else if cfg!(target_os = "windows") {
        Some("windows")
    } else {
        None
    }
}

fn updater_arch() -> Option<&'static str> {
    if cfg!(target_arch = "x86") {
        Some("i686")
    } else if cfg!(target_arch = "x86_64") {
        Some("x86_64")
    } else if cfg!(target_arch = "arm") {
        Some("armv7")
    } else if cfg!(target_arch = "aarch64") {
        Some("aarch64")
    } else if cfg!(target_arch = "riscv64") {
        Some("riscv64")
    } else {
        None
    }
}

/// Determine the "extract path" – the path that the updater should replace.
///
/// - Linux: the AppImage binary itself.
/// - macOS: the `.app` bundle (2 parents above the binary).
/// - Windows: the directory containing the binary.
pub fn extract_path_from_executable(executable_path: &std::path::Path) -> Option<&std::path::Path> {
    if cfg!(target_os = "linux") {
        return Some(executable_path);
    }
    if cfg!(target_os = "macos") {
        let macos = executable_path.parent()?;
        if macos.ends_with("Contents/MacOS") {
            return Some(macos.parent().unwrap().parent().unwrap());
        }
        return None;
    }
    if cfg!(target_os = "windows") {
        let extract_path = executable_path.parent()?;
        return Some(extract_path);
    }
    None
}

// ---------------------------------------------------------------------------
// check_for_update
// ---------------------------------------------------------------------------

/// Check whether a newer version is available at `endpoint`.
///
/// Returns `Ok(None)` when the current version is already up to date.
///
/// - `current_version`: the version of the running application.
/// - `app_version`: value of the `X-Alcom-Version` request header; the shipping
///   app passes its own `CARGO_PKG_VERSION`.
/// - `executable_path`: the running executable (the AppImage on Linux); when it
///   cannot be determined, the update is reported `NotUpdatable`.
/// - `report_failures_to_user` controls whether the caller also reports
///   failures to the user (e.g. as a toast).
pub async fn check_for_update(
    client: &reqwest::Client,
    endpoint: Url,
    current_version: Version,
    app_version: &'static str,
    executable_path: Option<PathBuf>,
    report_failures_to_user: bool,
) -> Result<Option<Update>> {
    // Build URL with template variables replaced
    let url: Url = endpoint;

    // Pinned to the shipping `vrc_get_gui` log target: the app logger keeps
    // `Debug` records only for `vrc_get*` targets, and the log view shows the
    // target (see `crate::logging`).
    log::debug!(target: "vrc_get_gui::updater", "checking for updates: {url}");

    let mut headers = HeaderMap::new();
    headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
    headers.insert("X-Alcom-Version", HeaderValue::from_static(app_version));
    headers.insert(
        "X-Alcom-OS",
        HeaderValue::from_static(updater_os().unwrap_or("unknown")),
    );
    headers.insert(
        "X-Alcom-Arch",
        HeaderValue::from_static(updater_arch().unwrap_or("unknown")),
    );

    let response = client.get(url).headers(headers).send().await.map_err(|e| {
        log::error!(gui_toast = report_failures_to_user; "failed to check for updates: {e}");
        Error::Reqwest(e)
    })?;

    if StatusCode::NO_CONTENT == response.status() {
        log::debug!(
            target: "vrc_get_gui::updater",
            "no update available (204 No Content)"
        );
        return Ok(None);
    }

    if !response.status().is_success() {
        let status = response.status();
        // One string feeds both the logged (and toasted) line and the error
        // payload, so downstream toast mappings never re-derive the text.
        let payload = format!("update endpoint returned {status}");
        log::error!(gui_toast = report_failures_to_user; "{payload}");
        return Err(Error::Network(payload));
    }

    let release: RemoteRelease = response.json().await?;
    log::debug!(target: "vrc_get_gui::updater", "parsed release version: {}", release.version);

    let should_update = release.version > current_version;
    if !should_update {
        return Ok(None);
    }

    let updater = updater_information(executable_path, client, &release);
    let updater_status = updater
        .as_ref()
        .err()
        .copied()
        .unwrap_or(UpdaterStatus::Updatable);

    Ok(Some(Update {
        current_version: current_version.to_string(),
        version: release.version.to_string(),
        body: release.notes.clone(),
        updater_status,
        updater: updater.ok(),
    }))
}

fn updater_information(
    executable_path: Option<PathBuf>,
    client: &reqwest::Client,
    release: &RemoteRelease,
) -> Result<UpdaterInformation, UpdaterStatus> {
    if cfg!(feature = "no-self-updater") {
        return Err(UpdaterStatus::UpdaterDisabled);
    }

    let arch = updater_arch().ok_or(UpdaterStatus::NoPlatform)?;
    let os = updater_os().ok_or(UpdaterStatus::NoPlatform)?;

    let platform = (release.platforms.get(&format!("{os}-{arch}")).cloned())
        .ok_or(UpdaterStatus::NoPlatform)?;

    let executable_path = executable_path.ok_or(UpdaterStatus::NotUpdatable)?;
    let executable_path = try_read_link(executable_path);
    let extract_path =
        extract_path_from_executable(&executable_path).ok_or(UpdaterStatus::NotUpdatable)?;

    #[allow(unused_mut)]
    let mut current_install = CurrentInstallMode::Unrelated;

    if cfg!(windows) {
        // This version of ALCOM is installed with inno setup.
        let current_user = find_install(true).map(PathBuf::from).map(try_read_link);
        let local_machine = find_install(false).map(PathBuf::from).map(try_read_link);

        if current_user.as_deref() == Some(extract_path) {
            current_install = CurrentInstallMode::UserInstall
        } else if local_machine.as_deref() == Some(extract_path) {
            current_install = CurrentInstallMode::MachineInstall
        } else {
            // None of two installation path matches current installation
            return Err(UpdaterStatus::NotUpdatable);
        }

        fn find_install(is_user: bool) -> Option<OsString> {
            cfg_select! {
                windows => {
                    use winreg::enums::HKEY_CURRENT_USER;
                    use winreg::enums::HKEY_LOCAL_MACHINE;

                    static REG_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{4C3D0631-AE29-4D20-A231-678D9CF8D6DB}_is1";
                    static REG_VALUE: &str = "Inno Setup: App Path";

                    let root = if is_user {
                        HKEY_CURRENT_USER
                    } else {
                        HKEY_LOCAL_MACHINE
                    };

                    winreg::RegKey::predef(root)
                        .open_subkey(REG_KEY)
                        .ok()?
                        .get_value(REG_VALUE)
                        .ok()
                }
                _ => {
                    let _ = is_user;
                    None
                }
            }
        }
    }

    return Ok(UpdaterInformation {
        client: client.clone(),
        platform,
        extract_path: extract_path.to_path_buf(),
        current_install,
        public_key: PUBLIC_KEY.to_string(),
    });

    fn try_read_link(path: PathBuf) -> PathBuf {
        std::fs::read_link(&path).unwrap_or(path)
    }
}

// ---------------------------------------------------------------------------
// Update – public handle returned by check_for_update
// ---------------------------------------------------------------------------

/// Represents an available update that can be downloaded and installed.
#[derive(Clone, Debug)]
pub struct Update {
    /// The version currently installed.
    pub current_version: String,
    /// The version available for download.
    pub version: String,
    /// Release notes from the update server.
    pub body: Option<String>,
    /// The status of the updater describes if auto update is possible, or reason why impossible
    /// if auto update is not possible.
    pub updater_status: UpdaterStatus,
    /// The information for updating application. only available if updater_status is Updatable
    pub updater: Option<UpdaterInformation>,
}

/// Swaps the test key into `update`'s signing-key slot, so the download phase
/// verifies against test keys instead of the production release key.
///
/// The field is crate-private; this is the supported seam for downstream test
/// paths (ticket #020: the gpui service's test signing key). Always compiled —
/// unlike the [`testharness`] module it needs no harness dependencies. No-op
/// when the update carries no updater information (non-
/// [`UpdaterStatus::Updatable`] statuses).
pub fn use_test_signing_key(update: &mut Update, public_key: &str) {
    if let Some(info) = update.updater.as_mut() {
        info.public_key = public_key.to_string();
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum UpdaterStatus {
    // NoUpdate: Expressed as None
    /// Update is found and can be updated automatically. UpdaterInformation is available
    ///
    /// User will proceed update.
    Updatable,
    /// Update is found, but installer or package for current architecture does not found.
    /// This can happen if platform support is removed.
    /// x86_64 macOS will become this state in near future, but other platforms may if new arch is expanded enough.
    ///
    /// Inform only
    NoPlatform,
    /// Update is found and installer is found, but current installation is different from
    /// the previous (detected) installation, or we failed to detect current installation path.
    ///
    /// Inform user to install update manually to prevent problem.
    NotUpdatable,
    /// Updater is disabled at build time. generally the installation is managed by package manager.
    ///
    /// Inform user to upgrade through package manager.
    /// Packager may customize information message by defining
    /// `VRC_GET_GUI_UPDATER_UPDATE_SUGGESTION_MESSAGE` environment variable at build time.
    UpdaterDisabled,
}

#[derive(Debug, Clone)]
pub struct UpdaterInformation {
    pub(crate) client: reqwest::Client,
    pub(crate) platform: ReleaseManifestPlatform,
    /// Path to replace during installation (app bundle on macOS, binary on Linux).
    pub(crate) extract_path: PathBuf,
    #[allow(dead_code)] // no meaning on non-windows
    pub(crate) current_install: CurrentInstallMode,
    /// Base64-encoded minisign public key that signs the update payload.
    ///
    /// Production builds carry [`common::PUBLIC_KEY`]; the test harness swaps
    /// in a throw-away test key.
    pub(crate) public_key: String,
}

/// How the current installation was detected (Windows only).
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[allow(dead_code)] // no meaning on non-windows
pub enum CurrentInstallMode {
    Unrelated, // Non windows
    UserInstall,
    MachineInstall,
}

impl UpdaterInformation {
    /// Download the update package, verify its signature, and install it.
    ///
    /// Download progress is reported through `progress`; the install procedure
    /// itself is delegated to `installer` so it can be observed (or replaced)
    /// by callers and tests – see [`UpdateInstaller`].
    pub async fn download_and_install(
        &self,
        progress: &dyn UpdateProgressSink,
        installer: &dyn UpdateInstaller,
    ) -> Result<()> {
        let bytes = self
            .download(|received, total| {
                progress.on_progress(UpdateProgress::DownloadProgress { received, total })
            })
            .await?;
        progress.on_progress(UpdateProgress::DownloadComplete);
        let Some(os) = InstallOs::current() else {
            panic!("Unsupported OS")
        };
        installer.install(&InstallRequest {
            os,
            bytes: &bytes,
            extract_path: &self.extract_path,
            args: &self.platform.args,
            current_install: self.current_install,
        })
    }

    async fn download(&self, mut on_chunk: impl FnMut(usize, Option<u64>)) -> Result<Vec<u8>> {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/octet-stream"),
        );

        let response = self
            .client
            .get(&self.platform.url)
            .headers(headers)
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(Error::Network(format!(
                "download request failed with status: {}",
                response.status()
            )));
        }

        let content_length: Option<u64> = response
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());

        let mut buffer = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            on_chunk(chunk.len(), content_length);
            buffer.extend_from_slice(&chunk);
        }

        verify_signature(&buffer, &self.platform.signature, &self.public_key).map_err(
            |e| match e {
                VerifySignatureError::InvalidBase64(e) => Error::InvalidBase64(e),
                VerifySignatureError::MiniSignError(e) => Error::Signature(e.to_string()),
                VerifySignatureError::SignatureIsNotUtf8 => {
                    Error::SignatureUtf8(self.platform.signature.clone())
                }
            },
        )?;

        Ok(buffer)
    }
}

// ---------------------------------------------------------------------------
// Install seam – progress subscription + per-OS install procedure
// ---------------------------------------------------------------------------

/// Progress of an update installation, reported through an [`UpdateProgressSink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProgress {
    /// A chunk of the payload was downloaded; `received` is the chunk size and
    /// `total` the announced `Content-Length` when known.
    DownloadProgress { received: usize, total: Option<u64> },
    /// The whole payload was downloaded and its signature verified.
    DownloadComplete,
}

/// Receives [`UpdateProgress`] events of an update installation.
///
/// This is the subscription seam replacing the Tauri event emit: the Tauri GUI
/// maps these events onto its frozen `InstallUpgradeProgress` channel payloads.
pub trait UpdateProgressSink: Send + Sync {
    fn on_progress(&self, progress: UpdateProgress);
}

/// Which operating system's install procedure to run.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum InstallOs {
    Linux,
    Darwin,
    Windows,
}

impl InstallOs {
    fn current() -> Option<InstallOs> {
        match updater_os() {
            Some("linux") => Some(InstallOs::Linux),
            Some("darwin") => Some(InstallOs::Darwin),
            Some("windows") => Some(InstallOs::Windows),
            _ => None,
        }
    }
}

/// Everything an install procedure needs for a verified update payload.
#[derive(Debug)]
pub struct InstallRequest<'a> {
    /// The OS whose install procedure should run (always the host OS in
    /// production; [`InstallOs::current`]).
    pub os: InstallOs,
    /// The downloaded payload, already verified against the signing key.
    pub bytes: &'a [u8],
    /// Path to replace during installation (app bundle on macOS, AppImage on
    /// Linux, install directory on Windows).
    pub extract_path: &'a Path,
    /// Command-line parameters for the Windows installer, from the release
    /// manifest. See [`common::ReleaseManifestPlatform::args`].
    pub args: &'a [String],
    /// How the current installation was detected (Windows only).
    pub current_install: CurrentInstallMode,
}

/// Performs the OS-level install procedure after a verified download.
///
/// [`SystemInstaller`] executes the real per-OS procedures:
/// - Windows: writes the installer to a temp file and launches it with
///   `ShellExecuteW` so UAC elevation works, then quits the app.
/// - macOS: extracts the `.app.tar.gz` into a directory on the same filesystem
///   as the app bundle, falling back to an elevated `osascript` helper re-exec.
/// - Linux: replaces the AppImage in-place through a same-device temp directory.
///
/// The procedures touch real OS state; tests substitute a recording
/// implementation to observe the install-procedure path without executing it.
pub trait UpdateInstaller: Send + Sync {
    fn install(&self, request: &InstallRequest<'_>) -> Result<()>;
}

/// The [`UpdateInstaller`] that executes the real per-OS install procedures.
pub struct SystemInstaller;

impl UpdateInstaller for SystemInstaller {
    fn install(&self, request: &InstallRequest<'_>) -> Result<()> {
        if cfg!(feature = "no-self-updater") {
            panic!("updater is disabled")
        }
        match request.os {
            InstallOs::Darwin => macos::install_macos(request),
            InstallOs::Windows => windows::install_windows(request),
            InstallOs::Linux => linux::install_linux(request),
        }
    }
}
