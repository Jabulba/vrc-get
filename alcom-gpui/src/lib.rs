/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Native GPUI frontend for ALCOM.
//!
//! The desktop app uses its own development identity and a single-instance
//! loop. Project data, settings and logging follow the upstream formats.
//! The native workspace and its project actions live in [`projects_view`].

pub mod app;
pub mod background;
pub mod cli;
pub mod cutover;
mod deep_links;
pub mod i18n;
pub mod identity;
pub mod logs;
pub mod manage;
pub mod packages;
pub(crate) mod picker;
pub mod projects;
pub mod projects_view;
pub mod settings;
pub mod settings_surface;
pub mod setup;
pub mod single_instance;
#[cfg(test)]
mod test_support;
pub mod theme;
pub mod thrown_error;
pub mod updater;
pub mod view_actions;
pub mod widgets;
pub mod window_state;
