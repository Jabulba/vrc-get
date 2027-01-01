/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! GPUI's representations of `vrc-get-vpm` versions and packages.
//!
//! Keep the `Tauri` names and serialized fields aligned with the corresponding
//! types in `vrc-get-gui/src/commands.rs` when comparing upstream changes.

use serde::{Deserialize, Serialize};
use vrc_get_vpm::version::Version;
use vrc_get_vpm::{PackageInfo, PackageManifest};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TauriVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: String,
    pub build: String,
}

impl From<&Version> for TauriVersion {
    fn from(value: &Version) -> Self {
        Self {
            major: value.major,
            minor: value.minor,
            patch: value.patch,
            pre: value.pre.as_str().to_string(),
            build: value.build.as_str().to_string(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TauriBasePackageInfo {
    pub name: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub version: TauriVersion,
    pub unity: Option<(u16, u8)>,
    pub changelog_url: Option<String>,
    pub documentation_url: Option<String>,
    pub vpm_dependencies: Vec<String>,
    pub legacy_packages: Vec<String>,
    pub is_yanked: bool,
}

pub fn safe_url(url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

impl TauriBasePackageInfo {
    pub fn new(package: &PackageManifest) -> Self {
        Self {
            name: package.name().to_string(),
            display_name: package.display_name().map(|v| v.to_string()),
            description: package.description().map(|v| v.to_string()),
            keywords: (package.aliases().iter().chain(package.keywords()))
                .map(|v| v.to_string())
                .collect(),
            version: package.version().into(),
            unity: package.unity().map(|v| (v.major(), v.minor())),
            changelog_url: package
                .changelog_url()
                .take_if(|x| safe_url(x))
                .map(|v| v.to_string()),
            documentation_url: package
                .documentation_url()
                .take_if(|x| safe_url(x))
                .map(|v| v.to_string()),
            vpm_dependencies: package
                .vpm_dependencies()
                .keys()
                .map(|x| x.to_string())
                .collect(),
            legacy_packages: package
                .legacy_packages()
                .iter()
                .map(|x| x.to_string())
                .collect(),
            is_yanked: package.is_yanked(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TauriPackage {
    #[serde(flatten)]
    pub base: TauriBasePackageInfo,

    pub source: TauriPackageSource,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum TauriPackageSource {
    LocalUser,
    Remote { id: String, display_name: String },
}

impl TauriPackage {
    pub fn new(package: &PackageInfo) -> Self {
        let source = if let Some(repo) = package.repo() {
            let id = repo.id().or(repo.url().map(|x| x.as_str())).unwrap();
            TauriPackageSource::Remote {
                id: id.to_string(),
                display_name: repo.name().unwrap_or(id).to_string(),
            }
        } else {
            TauriPackageSource::LocalUser
        };

        Self {
            base: TauriBasePackageInfo::new(package.package_json()),
            source,
        }
    }
}
