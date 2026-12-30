/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! The user-packages tab's behaviour contracts, ported from
//! `vrc-get-gui/app/_main/packages/user-packages/index.tsx`: the row's
//! display name and version rendering, and the add-package picker's
//! outcome-to-toast mapping.

use crate::widgets::toast::ToastKind;
use alcom_core::dto::TauriVersion;
use alcom_core::operations::packages::{AddUserPackagesOutcome, TauriUserPackage};

/// The row's display name: the package's display name, falling back to its
/// id (the old `pkgDisplayNames`).
pub fn display_name(pkg: &TauriUserPackage) -> &str {
    pkg.package
        .display_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(pkg.package.name.as_str())
}

/// The old `toVersionString`: `major.minor.patch`, `-pre` and `+build`
/// appended when present.
pub fn version_string(version: &TauriVersion) -> String {
    let mut text = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if !version.pre.is_empty() {
        text.push('-');
        text.push_str(&version.pre);
    }
    if !version.build.is_empty() {
        text.push('+');
        text.push_str(&version.build);
    }
    text
}

/// The toast the old `addUserPackageWithPicker` raises per outcome (the
/// old `onSuccess` switch): an invalid selection is an error; already-added
/// and successful are successes. A picker cancel never reaches this
/// mapping — the caller no-ops on an empty selection (the old
/// `NoFolderSelected`). A successful add also invalidates the query (the
/// caller re-reads).
pub fn add_outcome_toast(outcome: AddUserPackagesOutcome) -> Option<(ToastKind, &'static str)> {
    match outcome {
        AddUserPackagesOutcome::InvalidSelection => {
            Some((ToastKind::Error, "user packages:toast:invalid selection"))
        }
        AddUserPackagesOutcome::AlreadyAdded => Some((
            ToastKind::Success,
            "user packages:toast:package already added",
        )),
        AddUserPackagesOutcome::Successful => {
            Some((ToastKind::Success, "user packages:toast:package added"))
        }
    }
}

/// Whether a successful add invalidates the user-packages query (the old
/// `invalidateQueries` inside the `Successful` arm only).
pub fn add_invalidates(outcome: AddUserPackagesOutcome) -> bool {
    matches!(outcome, AddUserPackagesOutcome::Successful)
}

/// The remove-confirmation dialog's keys (the old inline `<Dialog>`).
pub const REMOVE_TITLE_KEY: &str = "user packages:dialog:remove package";
/// The remove-confirmation body's key.
pub const REMOVE_BODY_KEY: &str = "user packages:dialog:confirm remove description";
/// The remove-confirmation's confirm button key.
pub const REMOVE_BUTTON_KEY: &str = "user packages:dialog:button:remove package";

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, display_name: Option<&str>, version: TauriVersion) -> TauriUserPackage {
        TauriUserPackage {
            path: format!("/pkg/{name}"),
            package: alcom_core::dto::TauriBasePackageInfo {
                name: name.to_string(),
                display_name: display_name.map(str::to_string),
                description: None,
                keywords: vec![],
                version,
                unity: None,
                changelog_url: None,
                documentation_url: None,
                vpm_dependencies: vec![],
                legacy_packages: vec![],
                is_yanked: false,
            },
        }
    }

    fn version(major: u64, minor: u64, patch: u64, pre: &str, build: &str) -> TauriVersion {
        TauriVersion {
            major,
            minor,
            patch,
            pre: pre.to_string(),
            build: build.to_string(),
        }
    }

    #[test]
    fn display_name_falls_back_to_the_package_id() {
        assert_eq!(
            display_name(&pkg("com.example.local", None, version(1, 0, 0, "", ""))),
            "com.example.local"
        );
        assert_eq!(
            display_name(&pkg(
                "com.example.local",
                Some("Local"),
                version(1, 0, 0, "", "")
            )),
            "Local"
        );
    }

    #[test]
    fn version_string_matches_to_version_string() {
        assert_eq!(version_string(&version(1, 0, 0, "", "")), "1.0.0");
        assert_eq!(
            version_string(&version(3, 9, 0, "beta.1", "")),
            "3.9.0-beta.1"
        );
        assert_eq!(version_string(&version(1, 2, 3, "", "abc")), "1.2.3+abc");
        assert_eq!(
            version_string(&version(1, 2, 3, "rc.1", "abc")),
            "1.2.3-rc.1+abc"
        );
    }

    #[test]
    fn add_outcomes_map_to_the_old_toasts() {
        assert_eq!(
            add_outcome_toast(AddUserPackagesOutcome::InvalidSelection),
            Some((ToastKind::Error, "user packages:toast:invalid selection"))
        );
        assert!(!add_invalidates(AddUserPackagesOutcome::InvalidSelection));
        assert_eq!(
            add_outcome_toast(AddUserPackagesOutcome::AlreadyAdded),
            Some((
                ToastKind::Success,
                "user packages:toast:package already added"
            ))
        );
        assert!(!add_invalidates(AddUserPackagesOutcome::AlreadyAdded));
        assert_eq!(
            add_outcome_toast(AddUserPackagesOutcome::Successful),
            Some((ToastKind::Success, "user packages:toast:package added"))
        );
        assert!(add_invalidates(AddUserPackagesOutcome::Successful));
    }
}
