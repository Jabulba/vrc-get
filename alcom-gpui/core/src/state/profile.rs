// SPDX-License-Identifier: MPL-2.0

use std::fs::{File, TryLockError};
use std::io;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::watch;
use vrc_get_vpm::io::DefaultEnvironmentIo;

// Other applications and the CLI don't take GPUI locks. A repository
// download can leave a settings edit open for several minutes, so check the
// exact file contents again before committing it.
pub(super) struct Snapshot {
    path: std::path::PathBuf,
    pub contents: Option<Vec<u8>>,
}

impl Snapshot {
    pub async fn read(io: &DefaultEnvironmentIo, name: &str) -> io::Result<Self> {
        let path = io.resolve(name.as_ref());
        let contents = read_optional(&path).await?;
        Ok(Self { path, contents })
    }

    pub async fn verify(&self) -> io::Result<()> {
        if read_optional(&self.path).await? != self.contents {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Another app changed these settings. Refresh and try again.",
            ));
        }
        Ok(())
    }
}

async fn read_optional(path: &std::path::Path) -> io::Result<Option<Vec<u8>>> {
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Serializes GPUI edits across processes. Lock a stable file next to the
/// data because atomic saves replace the file being edited. Never unlink the
/// lock file. Closing the handle releases the lock even after a crash.
pub(super) async fn lock(io: &DefaultEnvironmentIo, name: &str) -> io::Result<File> {
    let dir = io.resolve("vrc-get".as_ref());
    tokio::fs::create_dir_all(&dir).await?;
    let file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(name))
        .await?
        .into_std()
        .await;
    // A stalled writer must not pin the runtime or keep controls busy forever.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::Error(e)) => return Err(e),
                Err(TryLockError::WouldBlock) => {
                    tokio::time::sleep(Duration::from_millis(10)).await
                }
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::WouldBlock,
            "Another GPUI session is saving changes. Try again.",
        )
    })?
}

/// VPM uses a process-local mutex on Unix. A second process can otherwise
/// read the same LiteDB image and overwrite an unrelated favorite or editor.
/// Queue a library scan's concurrent tasks here before opening file handles.
pub(crate) async fn database_write(io: &DefaultEnvironmentIo) -> io::Result<impl Send + use<>> {
    static QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let turn = QUEUE.lock().await;
    let file = lock(io, "gpui-database.lock").await?;
    check_available()?;
    Ok((file, turn))
}

// The original ALCOM doesn't participate in GPUI's locks. Observe its
// existing desktop identity without taking it or forwarding any arguments.
// Only the desktop process installs this monitor.
static ALCOM: OnceLock<watch::Receiver<bool>> = OnceLock::new();

pub fn alcom_running() -> bool {
    ALCOM.get().is_some_and(|rx| *rx.borrow())
}

pub(crate) fn check_available() -> io::Result<()> {
    if alcom_running() {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Close ALCOM before saving changes in GPUI.",
        ));
    }
    Ok(())
}

pub async fn watch_alcom() -> watch::Receiver<bool> {
    let (tx, rx) = watch::channel(false);
    #[cfg(target_os = "linux")]
    if let Err(err) = watch_session_bus(tx.clone()).await {
        log::warn!("Could not check whether ALCOM is open: {err}");
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        tx.send_replace(desktop_running());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let active = desktop_running();
                tx.send_if_modified(|last| std::mem::replace(last, active) != active);
            }
        });
    }
    ALCOM.get_or_init(|| rx).clone()
}

#[cfg(target_os = "linux")]
async fn watch_session_bus(tx: watch::Sender<bool>) -> zbus::Result<()> {
    use futures::StreamExt;
    const NAME: &str = "com.anatawa12.vrc-get-gui.SingleInstance";
    let connection = zbus::Connection::session().await?;
    let bus = zbus::fdo::DBusProxy::new(&connection).await?;
    // Subscribe first so a launch during the initial query is not missed.
    let mut changes = bus
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    tx.send_replace(bus.name_has_owner(NAME.try_into()?).await?);
    tokio::spawn(async move {
        while let Some(change) = changes.next().await {
            if let Ok(args) = change.args() {
                tx.send_replace(args.new_owner().is_some());
            }
        }
    });
    Ok(())
}

#[cfg(windows)]
fn desktop_running() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    // The single-instance plugin owns this hidden window even when minimized.
    unsafe {
        FindWindowW(
            w!("com.anatawa12.vrc-get-gui-sic"),
            w!("com.anatawa12.vrc-get-gui-siw"),
        )
        .is_ok()
    }
}

#[cfg(target_os = "macos")]
fn desktop_running() -> bool {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    objc2::rc::autoreleasepool(|_| {
        let id = NSString::from_str("com.anatawa12.vrc-get-gui");
        !NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).is_empty()
    })
}
