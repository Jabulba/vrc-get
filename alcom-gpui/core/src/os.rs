/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! OS-specific functionality shared by both UIs.
//!
//! The platform implementation is selected at compile time (Win32 on Windows,
//! X11/Wayland on Linux, NSWorkspace/NSRunningApplication on macOS). The
//! interfaces take plain values only, so no UI framework's window or app
//! handle types leak into the core; the UI layer adapts its own handles
//! (e.g. [`initialize`]'s app directory) at the call site.

pub use crate::unity_runtime::BringUnityToFrontResult;

/// How to start a process, in addition to the command line.
#[derive(Debug, Default)]
pub struct StartOptions {
    /// Append to `LD_LIBRARY_PATH` of the process
    #[cfg(target_os = "linux")]
    pub library_dir: Option<std::path::PathBuf>,
    /// Set to the environment of the process, overriding inherited values
    pub env: Vec<(String, String)>,
}

cfg_select! {
    windows => {
        #[path = "os/os_windows.rs"]
        mod platform;
    }
    unix => {
        #[path = "os/os_posix.rs"]
        mod platform;
    }
}

pub use platform::*;

/// Implements the core's Unity-dependency OS seam using this module's platform functions.
pub struct UnityDependencyOs;

impl crate::unity_dependency::UnityDependencyOs for UnityDependencyOs {
    fn is_read_only_mount(&self, path: &std::path::Path) -> bool {
        is_read_only_mount(path)
    }

    fn is_noexec(&self, path: &std::path::Path) -> bool {
        is_noexec(path)
    }

    #[cfg(target_os = "macos")]
    fn launch_app_bundle<'a>(
        &self,
        bundle: &'a std::path::Path,
    ) -> futures::future::BoxFuture<'a, std::io::Result<()>> {
        Box::pin(launch_app_bundle(bundle))
    }
}
