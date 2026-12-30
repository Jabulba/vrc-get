/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Unity editor process/window state, behind a platform seam.
//!
//! The Tauri GUI provides the platform implementation (Win32 window enumeration on
//! Windows, X11/Wayland/NSWorkspace activation elsewhere); the core only consumes
//! the [`UnityRuntimeCache`] trait.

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
/// Implementations are owned by the GUI layer; the core holds it as
/// `Arc<Mutex<dyn UnityRuntimeCache + Send>>` inside [`crate::state::UnityProjectState`].
pub trait UnityRuntimeCache: Send {
    /// Whether the Unity editor for `project_path` has finished loading and is ready.
    fn is_editor_ready(&mut self, project_path: &Path) -> bool;

    /// Activates the Unity editor window of `project_path`.
    fn bring_unity_to_front(&mut self, project_path: &Path) -> io::Result<BringUnityToFrontResult>;

    /// Drops cached process/window information.
    fn invalidate(&mut self);
}
