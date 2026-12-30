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
    return pipe_claim(&pipe_name(), argv);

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
#[cfg(any(unix, windows))]
fn forward(mut stream: impl std::io::Write, argv: &[String]) -> Result<()> {
    use anyhow::Context as _;

    let mut payload = serde_json::to_vec(argv).context("serializing forwarded argv")?;
    payload.push(b'\n');
    stream
        .write_all(&payload)
        .context("writing argv to the running dev instance")?;
    stream.flush().ok();
    Ok(())
}

#[cfg(any(unix, windows))]
fn receive(stream: impl std::io::Read, tx: &tokio::sync::mpsc::UnboundedSender<Vec<String>>) {
    use std::io::{BufRead, BufReader};
    let mut line = Vec::new();
    match BufReader::new(stream).read_until(b'\n', &mut line) {
        Ok(0) => {}
        Ok(_) => match serde_json::from_slice(&line) {
            Ok(args) => {
                let _ = tx.send(args);
            }
            Err(err) => log::warn!("dev instance: ignoring malformed argv: {err}"),
        },
        Err(err) => log::warn!("dev instance: reading forwarded argv failed: {err}"),
    }
}

#[cfg(unix)]
fn spawn_accept_thread(
    listener: std::os::unix::net::UnixListener,
) -> Result<UnboundedReceiver<Vec<String>>> {
    use anyhow::Context as _;

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("alcom-gpui-dev-instance".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    log::warn!("dev instance: accepting a connection failed; continuing");
                    continue;
                };
                receive(stream, &tx);
                if tx.is_closed() {
                    break;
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
fn pipe_claim(name: &str, argv: &[String]) -> Result<Instance> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};

    let mut retries = 2;
    loop {
        match std::fs::OpenOptions::new().write(true).open(name) {
            Ok(client) => {
                forward(client, argv)?;
                return Ok(Instance::Forwarded);
            }
            Err(err) if err.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0 as i32) => {
                return spawn_pipe_server(name).map(Instance::Primary);
            }
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && retries > 0 => {
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(err) => return Err(err.into()),
        }
    }
}

#[cfg(windows)]
fn spawn_pipe_server(name: &str) -> Result<UnboundedReceiver<Vec<String>>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::core::HSTRING;

    // Claim the name synchronously. Other launches can connect as soon as
    // this returns, including while the receiver thread is starting.
    let name = HSTRING::from(name);
    // SAFETY: name lives through the call. Transfer the owned handle to
    // File only on success so every exit path closes the pipe exactly once.
    let pipe = unsafe {
        let handle = CreateNamedPipeW(
            &name,
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            0,
            0,
            None,
        );
        if handle.is_invalid() {
            return Err(std::io::Error::last_os_error().into());
        }
        std::fs::File::from_raw_handle(handle.0)
    };
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("alcom-gpui-dev-instance".into())
        .spawn(move || {
            let handle = HANDLE(pipe.as_raw_handle());
            while !tx.is_closed() {
                // SAFETY: the thread owns the synchronous pipe for the loop.
                // A client may have connected before ConnectNamedPipe.
                if let Err(err) = unsafe { ConnectNamedPipe(handle, None) }
                    && err.code() != ERROR_PIPE_CONNECTED.to_hresult()
                {
                    log::warn!("dev instance: connecting the named pipe failed: {err}");
                    let _ = unsafe { DisconnectNamedPipe(handle) };
                    continue;
                }
                receive(&pipe, &tx);
                // SAFETY: the reader has finished. Reuse this server for the
                // next launch without releasing the name between clients.
                let _ = unsafe { DisconnectNamedPipe(handle) };
            }
        })?;
    Ok(rx)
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

    #[cfg(windows)]
    #[test]
    fn subsequent_launches_forward_to_the_same_pipe() {
        let name = format!("{PIPE_NAME_PREFIX}test-{}", std::process::id());
        assert!(!name.contains(SHIPPING_APP_ID));
        let Instance::Primary(mut rx) = pipe_claim(&name, &[]).unwrap() else {
            panic!("the test pipe was already in use");
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        for path in [
            "C:\\My Projects\\新しい.txt",
            "vcc://vpm/addRepo?url=https://example.com",
        ] {
            let args = vec![path.to_owned()];
            assert!(matches!(
                pipe_claim(&name, &args).unwrap(),
                Instance::Forwarded
            ));
            let received = runtime.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
                    .await
                    .unwrap()
            });
            assert_eq!(received, Some(args));
        }
    }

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
