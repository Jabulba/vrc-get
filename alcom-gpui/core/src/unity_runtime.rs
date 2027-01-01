/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The native app uses [`crate::os`] to find and activate Unity windows.
//! The corresponding upstream implementations are in
//! `vrc-get-gui/src/os_windows.rs` and `vrc-get-gui/src/os_posix.rs`.

use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BringUnityToFrontResult {
    BroughtToFront,
    FailedToBringToFront,
    WindowNotFound,
    Unsupported,
}

/// Platform-specific cache of Unity editor processes and windows.
///
/// [`crate::state::UnityProjectState`] holds the cache for the current platform.
pub trait UnityRuntimeCache: Send {
    /// Whether the Unity editor for `project_path` has finished loading and is ready.
    fn is_editor_ready(&mut self, project_path: &Path) -> bool;

    /// Activates the Unity editor window of `project_path`.
    fn bring_unity_to_front(&mut self, project_path: &Path) -> io::Result<BringUnityToFrontResult>;

    /// Drops cached process/window information.
    fn invalidate(&mut self);
}
