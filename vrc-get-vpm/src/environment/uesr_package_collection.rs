/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

use super::Settings;
use crate::PackageManifest;
use crate::io::DefaultEnvironmentIo;
use crate::package_manifest::LooseManifest;
use crate::utils::try_load_json;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct UserPackageCollection {
    user_packages: Vec<(PathBuf, PackageManifest)>,
}

impl UserPackageCollection {
    pub async fn load(settings: &Settings, io: &DefaultEnvironmentIo) -> Self {
        let mut user_packages = UserPackageCollection::new();
        for x in settings.user_package_folders() {
            user_packages.try_add_package(io, x).await;
        }
        user_packages
    }

    pub fn packages(&self) -> impl Iterator<Item = &(PathBuf, PackageManifest)> {
        self.user_packages.iter()
    }

    pub(crate) fn new() -> UserPackageCollection {
        Self {
            user_packages: Vec::new(),
        }
    }

    /// Read a candidate folder using the same manifest rules as registration,
    /// without modifying the user's package list.
    pub async fn load_manifest(
        io: &DefaultEnvironmentIo,
        folder: &Path,
    ) -> std::io::Result<Option<PackageManifest>> {
        Ok(
            try_load_json::<LooseManifest>(io, &folder.join("package.json"))
                .await?
                .map(|LooseManifest(manifest)| manifest),
        )
    }

    pub(crate) async fn try_add_package(&mut self, io: &DefaultEnvironmentIo, folder: &Path) {
        match Self::load_manifest(io, folder).await {
            Ok(Some(package_json)) => {
                self.user_packages.push((folder.to_owned(), package_json));
            }
            Ok(None) => {
                log::warn!("package.json not found in {}", folder.display());
            }
            Err(e) => {
                log::warn!("Failed to load package.json in {}: {e}", folder.display());
            }
        }
    }

    pub(crate) fn into_packages(self) -> Vec<(PathBuf, PackageManifest)> {
        self.user_packages
    }
}
