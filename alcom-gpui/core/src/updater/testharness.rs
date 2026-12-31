/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The end-to-end updater test harness (ticket #005), exposed for reuse.
//!
//! This module is the mock-endpoint + test-signing-key harness the updater
//! E2E tests build on: a localhost HTTP/1.1 mock update endpoint, throw-away
//! minisign test keys, manifest/payload builders, and the sandbox executable
//! paths. The crate's own updater tests use it under `cfg(test)`; downstream
//! crates (the GPUI GUI's updater E2E suite) enable it with the
//! `test-harness` cargo feature.
//!
//! Everything here is test-only: production builds compile neither the
//! module nor the optional `minisign` signing dependency it pulls in.

use base64::Engine as _;
use minisign::KeyPair;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::{InstallOs, UpdaterStatus};

// ---------------------------------------------------------------------------
// Mock update endpoint: a tiny localhost HTTP/1.1 server
// ---------------------------------------------------------------------------

/// One canned response the mock endpoint can serve on a route.
#[derive(Clone)]
pub enum MockResponse {
    /// Respond with this status and an empty body (e.g. 204, 500).
    Status(u16),
    /// Respond 200 with this body.
    Body(Vec<u8>),
}

/// One request the mock endpoint received, for assertions.
#[derive(Clone)]
pub struct RecordedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

impl RecordedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn method(&self) -> &str {
        &self.method
    }
}

/// Stands in for the update endpoint; records every request it receives.
pub struct MockUpdateServer {
    /// The endpoint base URL (`http://127.0.0.1:<ephemeral port>`).
    pub base_url: String,
    routes: Arc<Mutex<HashMap<String, MockResponse>>>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockUpdateServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let routes = Arc::new(Mutex::new(HashMap::new()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let handle = {
            let (routes, requests, shutdown) = (
                Arc::clone(&routes),
                Arc::clone(&requests),
                Arc::clone(&shutdown),
            );
            std::thread::spawn(move || serve(listener, routes, requests, shutdown))
        };

        Self {
            base_url: format!("http://127.0.0.1:{port}"),
            routes,
            requests,
            shutdown,
            handle: Some(handle),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    pub fn set_route(&self, path: &str, response: MockResponse) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), response);
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockUpdateServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(
    listener: TcpListener,
    routes: Arc<Mutex<HashMap<String, MockResponse>>>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    shutdown: Arc<AtomicBool>,
) {
    listener.set_nonblocking(true).unwrap();
    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, _addr)) => {
                // a client hanging up mid-request must not kill the server
                let _ = handle_connection(&mut stream, &routes, &requests);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            Err(_) => break,
        }
    }
}

fn handle_connection(
    stream: &mut TcpStream,
    routes: &Mutex<HashMap<String, MockResponse>>,
    requests: &Mutex<Vec<RecordedRequest>>,
) -> std::io::Result<()> {
    // Only accept() should poll. On Windows the new socket inherits that mode.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;

    // read the request head up to the terminating empty line
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte)? != 1 {
            return Ok(()); // client hung up before sending a full request
        }
        head.push(byte[0]);
        if head.len() > 64 * 1024 {
            return Ok(()); // request head too large; ignore the connection
        }
    }

    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    let Some(request_line) = lines.next() else {
        return Ok(());
    };
    let mut parts = request_line.split(' ');
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Ok(());
    };
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }

    requests.lock().unwrap().push(RecordedRequest {
        method: method.to_string(),
        path: path.to_string(),
        headers,
    });

    let (status, body) = match routes.lock().unwrap().get(path).cloned() {
        Some(MockResponse::Status(status)) => (status, Vec::new()),
        Some(MockResponse::Body(body)) => (200, body),
        None => (404, b"not found".to_vec()),
    };

    let reason = match status {
        200 => "OK",
        204 => "No Content",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Unknown",
    };

    if status == 204 {
        // 204 responses must not carry a body or a content length
        write!(
            stream,
            "HTTP/1.1 {status} {reason}\r\nconnection: close\r\n\r\n"
        )?;
    } else {
        write!(
            stream,
            "HTTP/1.1 {status} {reason}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )?;
        stream.write_all(&body)?;
    }
    stream.flush()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Test signing keys
// ---------------------------------------------------------------------------

/// A throw-away minisign key pair.
///
/// Production builds verify payloads against [`super::common::PUBLIC_KEY`];
/// the harness swaps the update's signing key to this key (see
/// [`use_test_signing_key`]), which is equivalent to a build whose releases
/// are signed with test keys.
pub struct TestKeys {
    key_pair: KeyPair,
    /// Base64-encoded public key box, the form [`super::common::verify_signature`] consumes.
    pub public_key: String,
}

impl TestKeys {
    pub fn generate() -> Self {
        let key_pair = KeyPair::generate_unencrypted_keypair().unwrap();
        // The manifest's public-key field carries the base64 of the whole
        // `minisign.pub` box text, the form `verify_signature` decodes.
        let public_key = base64::engine::general_purpose::STANDARD
            .encode(key_pair.pk.to_box().unwrap().to_string());
        Self {
            key_pair,
            public_key,
        }
    }

    /// Signs `bytes`, returning the signature in the manifest's base64 form.
    pub fn sign(&self, bytes: &[u8]) -> String {
        let signature = minisign::sign(
            Some(&self.key_pair.pk),
            &self.key_pair.sk,
            bytes,
            Some("timestamp:0\tfile:test"),
            Some("alcom-core updater test signature"),
        )
        .unwrap();
        base64::engine::general_purpose::STANDARD.encode(signature.to_string())
    }
}

// ---------------------------------------------------------------------------
// Harness fixtures
// ---------------------------------------------------------------------------

/// The "installed" version the harness checks against.
pub const CURRENT_VERSION: &str = "1.0.0";
/// The `X-Alcom-Version` request header value the harness sends.
pub const APP_VERSION_HEADER: &str = "0.0.0-test";

pub fn host_platform_key() -> String {
    format!(
        "{}-{}",
        super::updater_os().unwrap(),
        super::updater_arch().unwrap()
    )
}

pub fn platform(url: &str, signature: &str, args: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "url": url,
        "signature": signature,
        "args": args,
    })
}

pub fn release_manifest(
    version: &str,
    notes: Option<&str>,
    platform_key: &str,
    platform: serde_json::Value,
) -> String {
    serde_json::json!({
        "version": version,
        "notes": notes,
        "platforms": { platform_key: platform },
    })
    .to_string()
}

/// An executable path inside the sandbox that the host OS's
/// [`super::extract_path_from_executable`] maps to a stable extract path.
pub fn test_executable_path(dir: &Path) -> PathBuf {
    cfg_select! {
        target_os = "linux" => dir.join("ALCOM"),
        target_os = "macos" => dir.join("ALCOM.app").join("Contents/MacOS/ALCOM"),
        windows => dir.join("ALCOM.exe"),
        _ => unreachable!("unsupported test host"),
    }
}

/// The path [`super::extract_path_from_executable`] yields for [`test_executable_path`].
pub fn test_extract_path(dir: &Path) -> PathBuf {
    cfg_select! {
        target_os = "linux" => dir.join("ALCOM"),
        target_os = "macos" => dir.join("ALCOM.app"),
        windows => dir.to_path_buf(),
        _ => unreachable!("unsupported test host"),
    }
}

/// The status [`super::check_for_update`] must report for the harness's test
/// installation on the current host/feature set.
pub fn expected_test_status() -> UpdaterStatus {
    if cfg!(feature = "no-self-updater") {
        // disabled at build time; the check short-circuits before platform lookup
        UpdaterStatus::UpdaterDisabled
    } else if cfg!(windows) {
        // install-mode detection requires the ALCOM Inno Setup registry entry,
        // which never matches the sandbox executable path
        UpdaterStatus::NotUpdatable
    } else {
        UpdaterStatus::Updatable
    }
}

/// The install OS the download phase must select on this host.
pub fn expected_install_os() -> InstallOs {
    cfg_select! {
        target_os = "linux" => InstallOs::Linux,
        target_os = "macos" => InstallOs::Darwin,
        _ => panic!("the download phase only runs on unix test hosts"),
    }
}

// ---------------------------------------------------------------------------
// Payload builders
// ---------------------------------------------------------------------------

/// Builds a payload carrying the AppImage magic bytes (offset 8: "AI").
pub fn appimage_like_payload(marker: u8, len: usize) -> Vec<u8> {
    let mut bytes = vec![marker; len];
    bytes[8] = b'A';
    bytes[9] = b'I';
    bytes
}

/// Builds a tar.gz archive with the given entries, as the macOS and Linux
/// install procedures expect.
pub fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    {
        let mut archive = tar::Builder::new(&mut encoder);
        for &(path, contents) in entries {
            // `Entry::unpack` does not create missing parent directories, so
            // the archive carries explicit directory entries like real ones do.
            let components: Vec<&str> = path.split('/').collect();
            let mut dir = String::new();
            for component in &components[..components.len() - 1] {
                if !dir.is_empty() {
                    dir.push('/');
                }
                dir.push_str(component);
                dir.push('/');
                let mut header = tar::Header::new_gnu();
                header.set_path(&dir).unwrap();
                header.set_entry_type(tar::EntryType::Directory);
                header.set_mode(0o755);
                header.set_size(0);
                header.set_cksum();
                archive.append(&header, &[][..]).unwrap();
            }
            let mut header = tar::Header::new_gnu();
            header.set_path(path).unwrap();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_cksum();
            archive.append(&header, contents).unwrap();
        }
        archive.finish().unwrap();
    }
    encoder.finish().unwrap()
}

#[cfg(test)]
mod tests {
    use super::super::{
        CurrentInstallMode, Update, UpdaterInformation, common::ReleaseManifestPlatform,
        use_test_signing_key,
    };
    use super::*;

    #[test]
    fn endpoint_waits_for_the_rest_of_the_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        // Windows inherits this mode from the nonblocking listener.
        stream.set_nonblocking(true).unwrap();
        client.write_all(b"GET / HTTP/1.1\r\n").unwrap();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            client.write_all(b"Host: localhost\r\n\r\n").unwrap();
            client
        });
        let requests = Mutex::default();
        handle_connection(&mut stream, &Mutex::default(), &requests).unwrap();
        writer.join().unwrap();
        assert_eq!(requests.into_inner().unwrap().len(), 1);
    }

    #[test]
    fn test_keys_sign_and_verify_round_trip() {
        // The harness's central promise: a payload signed with the test keys
        // verifies against the swapped-in public key, and tampering breaks it.
        let keys = TestKeys::generate();
        let payload = appimage_like_payload(0x42, 256);
        let signature = keys.sign(&payload);

        let verified =
            super::super::common::verify_signature(&payload, &signature, &keys.public_key)
                .expect("a test-key signature must verify");
        assert!(verified);

        let tampered = appimage_like_payload(0x43, 256);
        let result =
            super::super::common::verify_signature(&tampered, &signature, &keys.public_key);
        // minisign reports the mismatch as an error (the download phase maps
        // it onto `Error::Signature`), never as a silent pass.
        assert!(result.is_err(), "a tampered payload must not verify");

        // The key-swap seam installs the test key into the signing-key slot.
        let mut update = Update {
            current_version: CURRENT_VERSION.to_string(),
            version: "999.0.0".to_string(),
            body: None,
            updater_status: UpdaterStatus::Updatable,
            updater: Some(UpdaterInformation {
                client: reqwest::Client::new(),
                platform: ReleaseManifestPlatform {
                    url: String::new(),
                    signature: String::new(),
                    args: Vec::new(),
                },
                extract_path: PathBuf::new(),
                current_install: CurrentInstallMode::Unrelated,
                public_key: String::new(),
            }),
        };
        use_test_signing_key(&mut update, &keys.public_key);
        assert_eq!(update.updater.as_ref().unwrap().public_key, keys.public_key);

        // A non-updatable update carries no signing key: the swap is a no-op.
        let mut bare = update;
        bare.updater_status = UpdaterStatus::NotUpdatable;
        bare.updater = None;
        use_test_signing_key(&mut bare, &keys.public_key);
        assert!(bare.updater.is_none());
    }
}
