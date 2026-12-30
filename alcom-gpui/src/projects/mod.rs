/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects-list screen (ticket #012): the parts the old UI's
//! `vrc-get-gui/app/_main/projects/` screen is composed of, rendered with the
//! widget kit ([`crate::widgets`]) and theme tokens ([`crate::theme`]) only.
//!
//! - [`listing`]: the screen's data behavior — project display info, the
//!   sort/search pipeline, date formatting, and the sorting/view-mode state
//!   machine — ported from the old UI's TypeScript so both UIs order, filter,
//!   and label projects identically.
//! - [`shell`]: the app shell's navigation sidebar.
//! - [`row_actions`]: the project row/grid controls shared by both views —
//!   favorite star, ellipsis menu trigger, Open Unity, Manage/Migrate,
//!   Backup.
//! - [`table`]: the list view (sortable table card + project rows).
//! - [`grid`]: the grid view (sort bar + project cards).
//! - [`mismatch`]: the VCC/ALCOM list-mismatch dialog content.
//! - [`icons`]: the lucide icon set the screen uses, as gpui svg path data.
//! - [`search_field`]: the header's editable search input.
//! - [`dialogs`]: the interaction dialogs — remove, rename display name,
//!   copy project, and the Unity-version dialogs (ticket #013).
//! - [`unity`]: the Open Unity pipeline — status, installation search, and
//!   launch (ticket #013).
//! - [`create`]: the create-project dialog — the template/Unity-version/
//!   location form, the creating spinner, and the missing-Unity-packages
//!   sub-dialog (ticket #031).
//! - [`unity_dependency`]: the missing-dependency fix-up dialog — the
//!   Rosetta/libxml2 bodies and their workarounds
//!   (`lib/unity-dependency.tsx`, ticket #031).

pub mod create;
pub mod dialogs;
pub mod grid;
pub mod icons;
pub mod listing;
pub mod mismatch;
pub mod row_actions;
pub mod search_field;
pub mod shell;
pub mod table;
pub mod unity;
pub mod unity_dependency;
