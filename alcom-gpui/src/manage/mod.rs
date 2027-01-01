/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The GPUI package manager for a Unity project.
//!
//! [`rows`] combines installed packages and repository versions. The
//! `workspace` module filters the table, tracks selection and plans upgrades.
//! [`changes`] prepares the confirmation dialog. [`view`] tracks requests
//! and pending changes, and [`render`] builds the anchored menus.
//!
//! [`migration`] decides which editor changes to offer. [`migration_flow`]
//! runs each step, using [`backup`] and the helpers in [`standalone`].

pub mod backup;
pub mod changes;
pub mod migration;
pub mod migration_flow;
pub mod render;
pub mod rows;
pub mod standalone;
pub mod view;
pub(crate) mod workspace;
