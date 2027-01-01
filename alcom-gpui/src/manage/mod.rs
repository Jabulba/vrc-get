/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The per-project package manager screen (ticket #014): the port of the
//! old UI's `vrc-get-gui/app/_main/projects/manage/` screen — the package
//! list with its columns and row information, the install/remove/reinstall/
//! resolve flows with their pending-change confirm dialog, and the generic
//! progress + cancellation plumbing ([`crate::background`]) the screen
//! drives.
//!
//! - [`rows`]: the package-list row model — the fold of the repository
//!   package cache and the project's installed packages into the rows the
//!   list renders (display fields, version buckets, sources, latest info).
//! - [`changes`]: the pending-change display logic — change categorization,
//!   confirm-dialog ordering and success messages.
//! - [`workspace`] filters rows, tracks selection and plans bulk changes.
//! - [`migration`]: the manage screen's heavy flows' decision contracts
//!   (ticket #015) — the Unity-version migration, the copy-project and the
//!   backup-project flows' pure logic.
//! - [`migration_flow`]: the Unity-version migration flow's runtime
//!   (ticket #015) — the port of the old `unityVersionChange`: its state
//!   machine and the Unity batch-mode invocation, riding [`crate::background`].
//! - [`backup`]: the backup-project flow's runtime orchestration (ticket
//!   #015) — the port of the old `project_create_backup` command, producing
//!   the same archive the old UI produces.
//! - [`standalone`]: the standalone manage-menu flows (ticket #026) —
//!   the copy/backup menu entries' backup dialog state machine and the
//!   production backup future shape, riding [`crate::background`].
//! - [`view`]: the screen's state — the four queries' load state, the row
//!   fold and the change flow's state
//!   machine.
//! - [`render`]: the screen's elements — header, body, menus and dialogs.

pub mod backup;
pub mod changes;
pub mod migration;
pub mod migration_flow;
pub mod render;
pub mod rows;
pub mod standalone;
pub mod view;
pub(crate) mod workspace;
