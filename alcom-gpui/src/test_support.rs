// SPDX-License-Identifier: MPL-2.0

use crate::{app::AppEnv, i18n::LocaleSet};
use alcom_core::logging::LogEntry;
use alcom_core::state::{GuiConfigState, PackagesState, SettingsState};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Once, mpsc};
use vrc_get_vpm::io::DefaultEnvironmentIo;

// Unix VPM uses one process-wide database lock. A suspended GPUI task can
// hold it while a different test blocks waiting for a Tokio read. Serialize
// test environments until their runtimes shut down, leaving production alone.
pub(crate) struct TestRuntime {
    inner: tokio::runtime::Runtime,
    _slot: MutexGuard<'static, ()>,
}

struct ErrorLogger(Mutex<Option<mpsc::Sender<LogEntry>>>);

impl log::Log for ErrorLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() == log::Level::Error
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata())
            && let Some(tx) = self.0.lock().unwrap().clone()
        {
            let _ = tx.send(LogEntry::new(record));
        }
    }

    fn flush(&self) {}
}

impl TestRuntime {
    fn new() -> Self {
        static SLOT: Mutex<()> = Mutex::new(());
        let slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let inner = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        Self { inner, _slot: slot }
    }

    // Only one TestRuntime owns the profile lock. A fresh receiver isolates
    // each capture while still collecting errors from Tokio workers.
    pub(crate) fn capture_errors(&self) -> mpsc::Receiver<LogEntry> {
        static LOGGER: ErrorLogger = ErrorLogger(Mutex::new(None));
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            log::set_logger(&LOGGER).unwrap();
            log::set_max_level(log::LevelFilter::Error);
        });
        let (tx, rx) = mpsc::channel();
        *LOGGER.0.lock().unwrap() = Some(tx);
        rx
    }
}

impl std::ops::Deref for TestRuntime {
    type Target = tokio::runtime::Runtime;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

pub(crate) fn test_env() -> (AppEnv, tempfile::TempDir, TestRuntime) {
    // The translations are immutable. Each profile chooses its own language.
    static LOCALES: LazyLock<Arc<LocaleSet>> =
        LazyLock::new(|| Arc::new(LocaleSet::for_workspace().unwrap()));

    let runtime = TestRuntime::new();
    let dir = tempfile::tempdir().unwrap();
    let io = DefaultEnvironmentIo::new(dir.path().to_path_buf().into_boxed_path());
    let settings = Arc::new(SettingsState::new());
    let packages = Arc::new(PackagesState::new());
    let http = alcom_core::state::new_http_client("alcom-gpui-test".to_string());
    let config = Arc::new(runtime.block_on(GuiConfigState::new_load(&io)).unwrap());
    let env = AppEnv {
        io,
        settings,
        packages,
        http,
        config,
        locales: Arc::clone(&LOCALES),
        tokio: runtime.handle().clone(),
        changes: Arc::new(alcom_core::state::ChangesState::default()),
        unity_state: Arc::new(alcom_core::state::UnityProjectState::new(
            alcom_core::os::UnityRuntimeCache::new(),
        )),
        unity_hub_update: Arc::new(alcom_core::unity_hub_update::UnityHubUpdateState::new()),
    };
    (env, dir, runtime)
}
