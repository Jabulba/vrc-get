/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! ALCOM operations for the native desktop app.
//!
//! This module owns the GPUI implementation of operations extracted from
//! upstream. Progress and log events reach the frontend through listeners.

pub mod compressor;
pub mod config;
pub mod deep_link;
pub mod dto;
pub mod error;
pub mod logging;
pub mod operations;
pub mod os;
pub mod project_name;
pub mod protocol;
pub mod state;
pub mod templates;
pub mod unity_dependency;
pub mod unity_hub_update;
pub mod unity_output;
pub mod unity_process;
pub mod unity_runtime;
pub mod updater;
pub mod utils;
