/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The old GUI's `toastThrownError` mapping, shared by every screen:
//! unrecoverable errors are skipped silently, localizable ones render
//! their translation, anything else its raw message.

use crate::i18n::Values;
use alcom_core::error::RustError;

/// One thrown error's display intent.
pub enum ThrownError {
    /// Unrecoverable: the old GUI skipped the toast.
    Skipped,
    /// Localizable: render the translation of `id` with `values`.
    Localizable { id: String, values: Values },
    /// Anything else: the raw message.
    Raw(String),
}

impl ThrownError {
    /// Classifies `err` the way the old GUI's `toastThrownError` did.
    pub fn of(err: RustError) -> Self {
        match err {
            RustError::Unrecoverable { .. } => Self::Skipped,
            RustError::Localizable(localizable) => Self::Localizable {
                id: localizable.id,
                values: localizable
                    .args
                    .iter()
                    .fold(Values::new(), |values, (key, value)| {
                        values.var(key.as_str(), value.clone())
                    }),
            },
            RustError::Handleable { message, .. } => Self::Raw(message),
        }
    }
}

/// The display message for `err`: the raw message, the localizable id, or
/// empty for a skipped error (the old `toastThrownError`'s toast body).
pub fn message(err: &RustError) -> String {
    match ThrownError::of(err.clone()) {
        ThrownError::Raw(message) => message,
        ThrownError::Localizable { id, .. } => id,
        ThrownError::Skipped => String::new(),
    }
}
