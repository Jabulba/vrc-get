/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

mod changes;
mod config;
mod packages;
mod profile;
mod settings;
mod templates;
mod unity;
mod updater;

pub use changes::*;
pub use config::*;
pub use packages::*;
pub use profile::{alcom_running, watch_alcom};
pub(crate) use profile::{check_available, database_write};
pub use settings::*;
pub use templates::*;
pub use unity::*;
pub use updater::*;

/// Builds the shared HTTP client with the ALCOM timeouts.
///
/// `user_agent` identifies the calling GUI; the Tauri GUI passes its own
/// `vrc-get-gui/<version> (...)` string to keep the request header unchanged.
pub fn new_http_client(user_agent: String) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(user_agent)
        // https://github.com/vrc-get/vrc-get/issues/2653
        // IDK why but it might take over 10 sec to connect / read
        .connect_timeout(std::time::Duration::from_secs(60))
        .read_timeout(std::time::Duration::from_secs(60))
        .timeout(std::time::Duration::from_secs(10 * 60)) // 10 minutes
        .build()
        .expect("building client")
}
