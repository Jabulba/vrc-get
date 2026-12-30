/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The licenses child route (ticket #016): the old
//! `vrc-get-gui/app/_main/settings/licenses/index.tsx` — the intro card and
//! one card per license over the settings page's scroll viewport. The old
//! page carries no nav bar; its copy is the shipping UI's literal English
//! (the licenses payload is not localized).

use std::sync::LazyLock;

#[derive(serde::Deserialize)]
pub(crate) struct License {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) packages: Vec<Package>,
}

/// One package a license covers.
#[derive(serde::Deserialize)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) url: String,
}

/// The bundled payload: the same JSON the old build plugin inlines
/// (`scripts/vite-build-license-json.ts`).
static LICENSES: LazyLock<Vec<License>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("licenses-data.json"))
        .expect("the bundled licenses payload parses")
});

pub(crate) fn licenses() -> &'static [License] {
    &LICENSES
}
