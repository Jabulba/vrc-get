/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Dev-scoped single-instance behavior for the GPUI dev app.
//!
//! gpui 0.3.0 provides no single-instance support (03-gpui-exploration.md
//! §2.5), so this module implements the app-level pattern: the first dev
//! instance owns an IPC endpoint; later instances forward their argv to it
//! and exit, and the running instance focuses its window and processes the
//! forwarded deep links.
//!
//! The endpoint is derived solely from the dev identity (ticket #008, spec
//! decision #11): it can never be the shipping app's single-instance
//! endpoint (tauri-plugin-single-instance keys on the shipping identifier),
//! so dev single-instance can neither steal focus nor argv from the shipping
//! app. Nothing here touches OS-level registration of any kind.

use anyhow::Result;
use tokio::sync::mpsc::UnboundedReceiver;

/// What [`claim`] decided for this process.
pub enum Instance {
    /// This process is the first dev instance. The receiver yields the argv
    /// forwarded by later instances.
    Primary(UnboundedReceiver<Vec<String>>),
    /// Another dev instance is running; argv was forwarded to it. The caller
    /// should exit.
    Forwarded,
    /// This platform has no IPC endpoint in the scaffold; run without
    /// single-instance behavior.
    Unsupported,
}

/// Claims the dev-instance endpoint for this process.
///
/// - If another dev instance holds the endpoint, its argv is forwarded to it
///   and [`Instance::Forwarded`] is returned.
/// - Otherwise this process becomes the primary instance and receives a
///   receiver of forwarded argv ([`Instance::Primary`]).
pub fn claim(argv: &[String]) -> Result<Instance> {
    #[cfg(unix)]
    return claim_at(&default_socket_path(), argv);

    #[cfg(windows)]
    return pipe_claim(argv);

    #[cfg(not(any(unix, windows)))]
    {
        let _ = argv;
        Ok(Instance::Unsupported)
    }
}

// ---------------------------------------------------------------------------
// Unix (Linux, macOS): domain socket
// ---------------------------------------------------------------------------

#[cfg(unix)]
const SOCKET_FILE_NAME: &str = "alcom-gpui-dev.sock";

/// The dev-instance socket path.
///
/// `XDG_RUNTIME_DIR` when set (the standard per-user socket location, cleaned
/// up on logout); otherwise inside the shared ALCOM data directory with a
/// clearly dev-scoped file name. The shipping app never reads either path.
#[cfg(unix)]
fn default_socket_path() -> std::path::PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return std::path::PathBuf::from(runtime_dir).join(SOCKET_FILE_NAME);
    }
    vrc_get_vpm::io::DefaultEnvironmentIo::new_default()
        .resolve(std::path::Path::new(SOCKET_FILE_NAME))
}

#[cfg(unix)]
fn claim_at(path: &std::path::Path, argv: &[String]) -> Result<Instance> {
    use anyhow::Context as _;
    use std::os::unix::net::{UnixListener, UnixStream};

    match UnixStream::connect(path) {
        Ok(stream) => {
            forward(stream, argv)?;
            Ok(Instance::Forwarded)
        }
        // No live listener: either no socket file yet, or a stale file left
        // behind by a previous dev instance.
        Err(err) if is_dead_endpoint(&err) => match UnixListener::bind(path) {
            Ok(listener) => Ok(Instance::Primary(spawn_accept_thread(listener)?)),
            Err(bind_err)
                if matches!(
                    bind_err.kind(),
                    // EADDRINUSE maps to different ErrorKind variants across
                    // rustc versions; a live endpoint is re-checked below.
                    std::io::ErrorKind::AddrInUse | std::io::ErrorKind::AlreadyExists
                ) =>
            {
                // Someone else bound between our connect and bind. If they
                // are live, forward to them; otherwise replace the stale file.
                if let Ok(stream) = UnixStream::connect(path) {
                    forward(stream, argv)?;
                    return Ok(Instance::Forwarded);
                }
                std::fs::remove_file(path)
                    .with_context(|| format!("removing stale dev socket {}", path.display()))?;
                let listener = UnixListener::bind(path)
                    .with_context(|| format!("binding dev socket {}", path.display()))?;
                Ok(Instance::Primary(spawn_accept_thread(listener)?))
            }
            Err(bind_err) => Err(anyhow::anyhow!(bind_err))
                .with_context(|| format!("binding dev socket {}", path.display())),
        },
        Err(err) => Err(anyhow::anyhow!(err))
            .with_context(|| format!("connecting to dev socket {}", path.display())),
    }
}

/// Whether a connect error means "no live primary instance" (missing socket
/// file, or socket file left behind by a dead one).
#[cfg(unix)]
fn is_dead_endpoint(err: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(
        err.kind(),
        ErrorKind::NotFound | ErrorKind::ConnectionRefused
    )
}

/// Sends `argv` as a newline-terminated JSON array.
#[cfg(unix)]
fn forward(mut stream: std::os::unix::net::UnixStream, argv: &[String]) -> Result<()> {
    use anyhow::Context as _;
    use std::io::Write as _;

    let mut payload = serde_json::to_vec(argv).context("serializing forwarded argv")?;
    payload.push(b'\n');
    stream
        .write_all(&payload)
        .context("writing argv to the running dev instance")?;
    stream.flush().ok();
    Ok(())
}

#[cfg(unix)]
fn spawn_accept_thread(
    listener: std::os::unix::net::UnixListener,
) -> Result<UnboundedReceiver<Vec<String>>> {
    use anyhow::Context as _;
    use std::io::{BufRead, BufReader};

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("alcom-gpui-dev-instance".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    log::warn!("dev instance: accepting a connection failed; continuing");
                    continue;
                };
                let mut reader = BufReader::new(stream);
                let mut line = Vec::new();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) => {}
                    Ok(_) => match serde_json::from_slice::<Vec<String>>(&line) {
                        Ok(args) => {
                            if tx.send(args).is_err() {
                                break; // the app is shutting down
                            }
                        }
                        Err(err) => log::warn!("dev instance: ignoring malformed argv: {err}"),
                    },
                    Err(err) => log::warn!("dev instance: reading forwarded argv failed: {err}"),
                }
            }
        })
        .context("spawning the dev-instance accept thread")?;
    Ok(rx)
}

// ---------------------------------------------------------------------------
// Windows: named pipe
// ---------------------------------------------------------------------------

#[cfg(windows)]
const PIPE_NAME_PREFIX: &str = r"\\.\pipe\alcom-gpui-dev-";

/// Per-user pipe name, so two users on one machine do not share a dev
/// instance (and never collide with the shipping app's identity).
#[cfg(windows)]
fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "unknown".to_string());
    format!("{PIPE_NAME_PREFIX}{user}")
}

#[cfg(windows)]
fn pipe_claim(argv: &[String]) -> Result<Instance> {
    use windows::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, WriteFile,
    };

    // ERROR_FILE_NOT_FOUND: no server exists. ERROR_PIPE_BUSY: a server
    // exists but is momentarily busy; retry briefly before giving up.
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_PIPE_BUSY: u32 = 231;

    let name = pipe_name();
    let name_wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

    let mut client: Option<HANDLE> = None;
    let mut last_err: Option<u32> = None;
    for attempt in 0..3 {
        // safety: name_wide outlives the call; a returned handle is owned here.
        let handle = unsafe {
            CreateFileW(
                name_wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
            client = Some(handle);
            break;
        }
        let code = unsafe { GetLastError() };
        if code == ERROR_FILE_NOT_FOUND {
            break; // become the server
        }
        if code == ERROR_PIPE_BUSY && attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        last_err = Some(code);
        break;
    }

    if let Some(handle) = client {
        let mut payload = serde_json::to_vec(argv)?;
        payload.push(b'\n');
        let mut written = 0u32;
        // safety: payload lives across the call; the handle is owned by this call.
        let ok = unsafe {
            WriteFile(
                handle,
                payload.as_ptr(),
                payload.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        unsafe { CloseHandle(handle) };
        anyhow::ensure!(ok != 0, "writing argv to the running dev instance failed");
        return Ok(Instance::Forwarded);
    }

    if let Some(code) = last_err {
        return Err(anyhow::anyhow!(
            "connecting to the dev-instance pipe failed (Win32 error {code})"
        ));
    }

    Ok(Instance::Primary(spawn_pipe_server(&name)?))
}

#[cfg(windows)]
fn spawn_pipe_server(name: &str) -> Result<UnboundedReceiver<Vec<String>>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let name = name.to_string();
    std::thread::Builder::new()
        .name("alcom-gpui-dev-instance".to_string())
        .spawn(move || pipe_accept_loop(&name, tx))
        .map_err(Into::into)?;
    Ok(rx)
}

#[cfg(windows)]
fn pipe_accept_loop(name: &str, tx: tokio::sync::mpsc::UnboundedSender<Vec<String>>) {
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    // ERROR_PIPE_CONNECTED: the client connected before we called
    // ConnectNamedPipe; that is a success, not an error.
    const ERROR_PIPE_CONNECTED: u32 = 535;

    let name_wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    loop {
        // safety: this thread exclusively owns the pipe handles below.
        let pipe = unsafe {
            CreateNamedPipeW(
                name_wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                0,
                0,
                0,
                std::ptr::null(),
            )
        };
        if pipe.is_null() || pipe == INVALID_HANDLE_VALUE {
            log::error!("dev instance: creating the named pipe failed; single-instance is off");
            return;
        }

        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };
        if connected == 0 {
            let err = unsafe { windows::Win32::Foundation::GetLastError() };
            if err != ERROR_PIPE_CONNECTED {
                log::warn!("dev instance: waiting for a pipe client failed (Win32 error {err})");
                unsafe { CloseHandle(pipe) };
                continue;
            }
        }

        let mut buf = Vec::new();
        loop {
            let mut chunk = [0u8; 4096];
            let mut read = 0u32;
            // safety: chunk/read are stack-local; the pipe handle is owned here.
            let ok = unsafe {
                ReadFile(
                    pipe,
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read as usize]);
            if buf.contains(&b'\n') {
                break;
            }
        }

        match serde_json::from_slice::<Vec<String>>(&buf) {
            Ok(args) => {
                if tx.send(args).is_err() {
                    unsafe { DisconnectNamedPipe(pipe) };
                    unsafe { CloseHandle(pipe) };
                    break; // the app is shutting down
                }
            }
            Err(err) => log::warn!("dev instance: ignoring malformed argv: {err}"),
        }

        unsafe { DisconnectNamedPipe(pipe) };
        unsafe { CloseHandle(pipe) };
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipping app's identifier (vrc-get-gui/Tauri.toml). The dev
    /// endpoint must share nothing with it — that is the acceptance criterion
    /// "cannot steal focus or argv from the shipping app".
    const SHIPPING_APP_ID: &str = "com.anatawa12.vrc-get-gui";

    #[cfg(unix)]
    #[test]
    fn first_instance_owns_the_endpoint_and_receives_forwarded_argv() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("instance.sock");

        let Instance::Primary(mut rx) = claim_at(&socket, &["first".to_string()]).unwrap() else {
            panic!("the first claim must become the primary instance")
        };

        let forwarded = vec!["vcc://vpm/addRepo?url=https://example.com".to_string()];
        assert!(matches!(
            claim_at(&socket, &forwarded).unwrap(),
            Instance::Forwarded
        ));

        let received = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(rx.recv())
            .expect("the primary instance must receive the forwarded argv");
        assert_eq!(received, forwarded);
    }

    #[cfg(unix)]
    #[test]
    fn a_stale_socket_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("instance.sock");

        // Simulate a crashed instance: a socket file with no listener.
        let stale = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        drop(stale);
        assert!(socket.exists());

        assert!(matches!(
            claim_at(&socket, &["second".to_string()]).unwrap(),
            Instance::Primary(_)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn the_default_endpoint_is_dev_scoped() {
        let path = default_socket_path();
        let text = path.to_string_lossy();
        assert!(
            text.contains("alcom-gpui-dev"),
            "endpoint must carry the dev identity: {text}"
        );
        assert!(
            !text.contains(SHIPPING_APP_ID),
            "endpoint must not collide with the shipping app: {text}"
        );
    }
}
