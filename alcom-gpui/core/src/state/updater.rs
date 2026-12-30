/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The versioned slot holding the latest update-check result.
//!
//! The check command stores its [`Update`] here and returns the slot's
//! version; the install command takes the slot and refuses to install unless
//! the version still matches, so a stale update dialog can never install a
//! different update.

use atomicbox::AtomicOptionBox;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::updater::Update;

struct UpdateResponseInfo {
    version: u32,
    data: Update,
}

impl UpdateResponseInfo {
    fn new(data: Update) -> Self {
        static VERSION: AtomicU32 = AtomicU32::new(0);

        let version = VERSION.fetch_add(1, Ordering::AcqRel);
        Self { version, data }
    }
}

/// The versioned slot for update-check results; see the module documentation.
pub struct UpdaterState {
    inner: AtomicOptionBox<UpdateResponseInfo>,
}

impl UpdaterState {
    pub fn new() -> Self {
        Self {
            inner: AtomicOptionBox::none(),
        }
    }

    /// Stores `data` and returns the version it was stored under.
    pub fn set(&self, data: Update) -> u32 {
        let info = UpdateResponseInfo::new(data);
        let version = info.version;
        self.inner.store(Some(Box::new(info)), Ordering::AcqRel);
        version
    }

    /// Takes the slot, if any.
    pub fn take(&self) -> Option<UpdaterStateLoadResult> {
        self.inner
            .take(Ordering::AcqRel)
            .map(|inner| UpdaterStateLoadResult { inner: *inner })
    }
}

impl Default for UpdaterState {
    fn default() -> Self {
        Self::new()
    }
}

/// A taken [`UpdaterState`] slot, paired with the version it was stored under.
pub struct UpdaterStateLoadResult {
    inner: UpdateResponseInfo,
}

impl UpdaterStateLoadResult {
    /// The version the update was stored under.
    pub fn version(&self) -> u32 {
        self.inner.version
    }

    /// The stored [`Update`].
    pub fn into_data(self) -> Update {
        self.inner.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::{Update, UpdaterStatus};

    fn update() -> Update {
        Update {
            current_version: "1.0.0".to_string(),
            version: "2.0.0".to_string(),
            body: None,
            updater_status: UpdaterStatus::Updatable,
            updater: None,
        }
    }

    #[test]
    fn version_slot_increments_and_clears_on_take() {
        let state = UpdaterState::new();

        // The version counter is process-global: assert relatively so this
        // test does not depend on whether another test stored updates first.
        let first = state.set(update());
        let second = state.set(update());
        assert_eq!(second, first + 1);

        let taken = state.take().expect("the slot holds the latest update");
        assert_eq!(taken.version(), second);
        assert_eq!(taken.into_data().version, "2.0.0");

        // taking again finds the slot empty: a stale dialog cannot reinstall
        assert!(state.take().is_none());
    }
}
