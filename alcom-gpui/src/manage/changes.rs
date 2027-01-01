/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Group the resolver's pending changes for review, decide when Apply
//! needs a second check and choose the message after each operation.

use std::cmp::Ordering;
use std::collections::HashMap;

use alcom_core::dto::{TauriBasePackageInfo, TauriPackage, TauriVersion};
use alcom_core::operations::project::{
    TauriConflictInfo, TauriPackageChange, TauriPrereleasePreference, TauriRemoveReason,
};

use super::rows::{VRCSDK_PACKAGES, compare_version, to_version_string};

/// The old UI's `PackageChangeCategory` enum; the discriminant is the
/// dialog's group order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackageChangeCategory {
    /// A package the project does not have yet.
    InstallNew = 0,
    /// A major-version upgrade (breaking).
    UpgradeMajor = 1,
    /// A minor/patch upgrade.
    Upgrade = 2,
    /// A downgrade to an older version.
    Downgrade = 3,
    /// Removed because the user requested it.
    UninstallRequested = 4,
    /// Removed because it is unused.
    UninstallUnused = 5,
    /// Removed because it is a legacy package.
    UninstallLegacy = 6,
    /// Reinstalled at the same version.
    Reinstall = 7,
}

/// One categorized change as the confirm dialog renders it.
#[derive(Debug, Clone)]
pub struct PackageChangeDisplay {
    /// The package id.
    pub package_id: String,
    /// The display name: the installing package's, the installed
    /// package's, or the id as fallback.
    pub display_name: String,
    /// The category and its version details.
    pub kind: ChangeKind,
}

/// The version details behind a [`PackageChangeDisplay`].
#[derive(Debug, Clone)]
pub enum ChangeKind {
    /// `Upgrade <name> version <previous> to <version>` (+ breaking note).
    UpgradeMajor {
        version: TauriVersion,
        previous_version: TauriVersion,
    },
    /// `Upgrade <name> version <previous> to <version>`.
    Upgrade {
        version: TauriVersion,
        previous_version: TauriVersion,
    },
    /// `Downgrade <name> version <previous> to <version>`.
    Downgrade {
        version: TauriVersion,
        previous_version: TauriVersion,
    },
    /// `Reinstall <name> version <version>`.
    Reinstall { version: TauriVersion },
    /// `Install <name> version <version>`.
    InstallNew { version: TauriVersion },
    /// `Remove <name> as you requested`.
    UninstallRequested,
    /// `Remove <name> which is unused`.
    UninstallUnused,
    /// `Remove <name> since it's a legacy package`.
    UninstallLegacy,
}

impl PackageChangeDisplay {
    /// The category this change sorts into (the dialog's group key).
    pub fn category(&self) -> PackageChangeCategory {
        match self.kind {
            ChangeKind::InstallNew { .. } => PackageChangeCategory::InstallNew,
            ChangeKind::UpgradeMajor { .. } => PackageChangeCategory::UpgradeMajor,
            ChangeKind::Upgrade { .. } => PackageChangeCategory::Upgrade,
            ChangeKind::Downgrade { .. } => PackageChangeCategory::Downgrade,
            ChangeKind::UninstallRequested => PackageChangeCategory::UninstallRequested,
            ChangeKind::UninstallUnused => PackageChangeCategory::UninstallUnused,
            ChangeKind::UninstallLegacy => PackageChangeCategory::UninstallLegacy,
            ChangeKind::Reinstall { .. } => PackageChangeCategory::Reinstall,
        }
    }
}

/// Categorizes one pending change against the project's installed
/// packages, like the old UI's `categorizeChange`.
pub fn categorize_change(
    pkg_id: &str,
    change: &TauriPackageChange,
    installed: &HashMap<String, TauriBasePackageInfo>,
) -> PackageChangeDisplay {
    match change {
        TauriPackageChange::InstallNew(install) => {
            let name = install
                .display_name
                .clone()
                .unwrap_or_else(|| install.name.clone());
            let kind = match installed.get(pkg_id) {
                None => ChangeKind::InstallNew {
                    version: install.version.clone(),
                },
                Some(installed_pkg) => {
                    match compare_version(&installed_pkg.version, &install.version) {
                        Ordering::Greater => ChangeKind::Downgrade {
                            version: install.version.clone(),
                            previous_version: installed_pkg.version.clone(),
                        },
                        Ordering::Equal => ChangeKind::Reinstall {
                            version: install.version.clone(),
                        },
                        Ordering::Less => {
                            if is_upgrading_majorly(
                                pkg_id,
                                &installed_pkg.version,
                                &install.version,
                            ) {
                                ChangeKind::UpgradeMajor {
                                    version: install.version.clone(),
                                    previous_version: installed_pkg.version.clone(),
                                }
                            } else {
                                ChangeKind::Upgrade {
                                    version: install.version.clone(),
                                    previous_version: installed_pkg.version.clone(),
                                }
                            }
                        }
                    }
                }
            };
            PackageChangeDisplay {
                package_id: pkg_id.to_string(),
                display_name: name,
                kind,
            }
        }
        TauriPackageChange::Remove(reason) => {
            let name = installed
                .get(pkg_id)
                .and_then(|pkg| pkg.display_name.clone())
                .unwrap_or_else(|| pkg_id.to_string());
            let kind = match reason {
                TauriRemoveReason::Requested => ChangeKind::UninstallRequested,
                TauriRemoveReason::Legacy => ChangeKind::UninstallLegacy,
                TauriRemoveReason::Unused => ChangeKind::UninstallUnused,
            };
            PackageChangeDisplay {
                package_id: pkg_id.to_string(),
                display_name: name,
                kind,
            }
        }
    }
}

/// Groups the categorized changes the way the confirm dialog lists them:
/// sorted by package id, then grouped by category, groups ordered by the
/// category discriminant.
pub fn group_changes_for_dialog(
    changes: Vec<PackageChangeDisplay>,
) -> Vec<(PackageChangeCategory, Vec<PackageChangeDisplay>)> {
    // the old dialog sorts by package id, then groups by category
    let mut changes = changes;
    changes.sort_by(|a, b| a.package_id.cmp(&b.package_id));
    let mut grouped: Vec<(PackageChangeCategory, Vec<PackageChangeDisplay>)> = Vec::new();
    for change in changes {
        let category = change.category();
        match grouped.iter_mut().find(|(group, _)| *group == category) {
            Some((_, members)) => members.push(change),
            None => grouped.push((category, vec![change])),
        }
    }
    grouped.sort_by_key(|(category, _)| *category);
    grouped
}

/// Whether the change set needs the breaking-changes warning (any major
/// upgrade) or the incompatibility warning (any conflict).
pub fn needs_care(
    changes: &[PackageChangeDisplay],
    conflicts: &[(String, TauriConflictInfo)],
) -> bool {
    changes
        .iter()
        .any(|change| change.category() == PackageChangeCategory::UpgradeMajor)
        || !conflicts.is_empty()
}

/// Whether the confirm dialog's Apply button waits a second before
/// accepting the click (breaking changes, conflicts, or kept missing
/// packages make the change set worth a double check).
pub fn needs_double_check(
    changes: &[PackageChangeDisplay],
    conflicts: &[(String, TauriConflictInfo)],
    skipped_missing: &[(String, String)],
) -> bool {
    needs_care(changes, conflicts) || !skipped_missing.is_empty()
}

/// One operation the screen can request — the old UI's `RequestedOperation`.
#[derive(Debug, Clone)]
// The variants differ in size because operations carry their packages;
// these are transient UI state, never walked in a hot path.
#[allow(clippy::large_enum_variant)]
pub enum RequestedOperation {
    /// Install one package at the given version.
    Install {
        pkg: TauriPackage,
        has_unity_incompatible_latest: bool,
    },
    /// Install the upgrade-all selection.
    UpgradeAll {
        has_unity_incompatible_latest: bool,
        packages: Vec<TauriPackage>,
        prerelease_preference: TauriPrereleasePreference,
    },
    /// Resolve the project's dependencies.
    Resolve,
    /// Reinstall every installed package.
    ReinstallAll,
    /// Remove one package.
    Remove {
        display_name: String,
        package_id: String,
    },
    /// Install the bulk selection.
    BulkInstalled {
        has_unity_incompatible_latest: bool,
        packages: Vec<TauriPackage>,
        prerelease_preference: TauriPrereleasePreference,
    },
    /// Reinstall the bulk selection.
    BulkReinstalled { package_ids: Vec<String> },
    /// Remove the bulk selection.
    BulkRemoved { package_ids: Vec<String> },
}

/// One toast the old UI raises after applying an operation
/// (`showToast`): a success toast plus, sometimes, an info toast about a
/// newer latest that Unity cannot run.
#[derive(Debug, Clone)]
pub enum ToastMessage {
    /// `tt(key, values)` with the placeholder values in order.
    Success {
        key: &'static str,
        values: Vec<(&'static str, String)>,
    },
    /// `tt(key)` without placeholders.
    Info { key: &'static str },
}

/// The toasts [`RequestedOperation`] announces once applied
/// (`showToast`'s switch): every arm names the same triple — the success
/// key, its placeholder values, and the incompatible-unity info key when
/// the operation carries one — and the single construction site at the
/// end builds the success toast plus, when present, the info toast about
/// a newer latest that Unity cannot run.
pub fn toast_for_operation(operation: &RequestedOperation) -> Vec<ToastMessage> {
    // The bulk-flavor info key, shared by both bulk operations; the
    // single-install flavor carries its own singular key.
    let some_incompatible =
        "projects:manage:toast:some package has newer latest with incompatible unity";
    let (key, values, incompatible_info) = match operation {
        RequestedOperation::Install {
            pkg,
            has_unity_incompatible_latest,
        } => (
            "projects:manage:toast:package installed",
            vec![
                (
                    "name",
                    pkg.base
                        .display_name
                        .clone()
                        .unwrap_or_else(|| pkg.base.name.clone()),
                ),
                ("version", to_version_string(&pkg.base.version)),
            ],
            (*has_unity_incompatible_latest).then_some(
                "projects:manage:toast:the package has newer latest with incompatible unity",
            ),
        ),
        RequestedOperation::UpgradeAll {
            has_unity_incompatible_latest,
            ..
        } => (
            "projects:manage:toast:all packages upgraded",
            vec![],
            (*has_unity_incompatible_latest).then_some(some_incompatible),
        ),
        RequestedOperation::Resolve => ("projects:manage:toast:resolved", vec![], None),
        RequestedOperation::ReinstallAll => (
            "projects:manage:toast:all packages reinstalled",
            vec![],
            None,
        ),
        RequestedOperation::Remove { display_name, .. } => (
            "projects:manage:toast:package removed",
            vec![("name", display_name.clone())],
            None,
        ),
        RequestedOperation::BulkInstalled {
            has_unity_incompatible_latest,
            ..
        } => (
            "projects:manage:toast:selected packages installed",
            vec![],
            (*has_unity_incompatible_latest).then_some(some_incompatible),
        ),
        RequestedOperation::BulkReinstalled { .. } => (
            "projects:manage:toast:selected packages reinstalled",
            vec![],
            None,
        ),
        RequestedOperation::BulkRemoved { .. } => (
            "projects:manage:toast:selected packages removed",
            vec![],
            None,
        ),
    };
    let mut toasts = vec![ToastMessage::Success { key, values }];
    toasts.extend(incompatible_info.map(|key| ToastMessage::Info { key }));
    toasts
}

/// The core command each [`RequestedOperation`] maps to, with its
/// arguments — the old UI's `createChanges` switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateChangesCommand {
    /// `project_install_packages(path, installs, prerelease_preference)`.
    InstallPackages {
        installs: Vec<(String, String)>,
        prerelease_preference: TauriPrereleasePreference,
    },
    /// `project_resolve(path)`.
    Resolve,
    /// `project_reinstall_packages(path, ids)`.
    ReinstallPackages { package_ids: Vec<String> },
    /// `project_remove_packages(path, names)`.
    RemovePackages { names: Vec<String> },
}

/// The core call [`RequestedOperation`] builds its pending changes with
/// (`createChanges`' switch — note reinstall-all and resolve share
/// `project_resolve`).
pub fn create_changes_command(operation: &RequestedOperation) -> CreateChangesCommand {
    match operation {
        RequestedOperation::Install { pkg, .. } => CreateChangesCommand::InstallPackages {
            installs: vec![(pkg.base.name.clone(), to_version_string(&pkg.base.version))],
            prerelease_preference: TauriPrereleasePreference::FollowSettings,
        },
        RequestedOperation::UpgradeAll {
            packages,
            prerelease_preference,
            ..
        }
        | RequestedOperation::BulkInstalled {
            packages,
            prerelease_preference,
            ..
        } => CreateChangesCommand::InstallPackages {
            installs: packages
                .iter()
                .map(|pkg| (pkg.base.name.clone(), to_version_string(&pkg.base.version)))
                .collect(),
            prerelease_preference: *prerelease_preference,
        },
        // reinstall-all shares `project_resolve` with resolve, exactly
        // like the old UI's createChanges
        RequestedOperation::Resolve | RequestedOperation::ReinstallAll => {
            CreateChangesCommand::Resolve
        }
        RequestedOperation::Remove { package_id, .. } => CreateChangesCommand::RemovePackages {
            names: vec![package_id.clone()],
        },
        RequestedOperation::BulkReinstalled { package_ids } => {
            CreateChangesCommand::ReinstallPackages {
                package_ids: package_ids.clone(),
            }
        }
        RequestedOperation::BulkRemoved { package_ids } => CreateChangesCommand::RemovePackages {
            names: package_ids.clone(),
        },
    }
}

/// Whether the upgrade from `prev` to `new` counts as a major version
/// jump (`isUpgradingMajorly`): the first non-zero segment is the major
/// version; while the major is zero the minor (and at 0.0.x the patch)
/// carries it; the VRChat SDK packages use Branding.Breaking.Bumps, so a
/// minor bump is a major bump for them.
pub fn is_upgrading_majorly(
    pkg_id: &str,
    prev_version: &TauriVersion,
    new_version: &TauriVersion,
) -> bool {
    // generic case: the first non-zero version number will be the major
    // version
    if prev_version.major != new_version.major {
        return true;
    }
    if prev_version.major == 0 {
        if prev_version.minor != new_version.minor {
            return true;
        }
        if prev_version.minor == 0 && prev_version.patch != new_version.patch {
            return true;
        }
    }
    // Special case: VRChat SDK uses Branding.Breaking.Bumps. Therefore
    // the second number bump means major version bump.
    if VRCSDK_PACKAGES.contains(&pkg_id) && prev_version.minor != new_version.minor {
        return true;
    }
    // No conditions met so it's not major bump
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(major: u64, minor: u64, patch: u64) -> TauriVersion {
        TauriVersion {
            major,
            minor,
            patch,
            pre: String::new(),
            build: String::new(),
        }
    }

    fn base_info(name: &str, version: TauriVersion) -> TauriBasePackageInfo {
        TauriBasePackageInfo {
            name: name.to_string(),
            display_name: Some(name.to_string()),
            description: None,
            keywords: vec![],
            version,
            unity: Some((2022, 3)),
            changelog_url: None,
            documentation_url: None,
            vpm_dependencies: vec![],
            legacy_packages: vec![],
            is_yanked: false,
        }
    }

    fn installed_map(entries: &[(&str, TauriVersion)]) -> HashMap<String, TauriBasePackageInfo> {
        entries
            .iter()
            .map(|(name, version)| (name.to_string(), base_info(name, version.clone())))
            .collect()
    }

    fn pkg(name: &str, version: TauriVersion) -> TauriPackage {
        TauriPackage {
            base: base_info(name, version),
            source: alcom_core::dto::TauriPackageSource::Remote {
                id: "official".to_string(),
                display_name: "VRChat Official".to_string(),
            },
        }
    }

    /// A package the project does not have: a plain install.
    #[test]
    fn categorizes_install_new() {
        let change = TauriPackageChange::InstallNew(Box::new(base_info(
            "com.example.pkg",
            version(1, 0, 0),
        )));
        let installed = installed_map(&[]);
        let display = categorize_change("com.example.pkg", &change, &installed);
        assert_eq!(display.category(), PackageChangeCategory::InstallNew);
        assert_eq!(display.display_name, "com.example.pkg");
    }

    /// An installed package moving to a newer version: upgrade, or
    /// upgrade-major when the version jump is a major bump.
    #[test]
    fn categorizes_upgrade_and_major_upgrade() {
        let installed = installed_map(&[("com.example.pkg", version(1, 0, 0))]);
        let upgrade = TauriPackageChange::InstallNew(Box::new(base_info(
            "com.example.pkg",
            version(1, 1, 0),
        )));
        let display = categorize_change("com.example.pkg", &upgrade, &installed);
        assert_eq!(display.category(), PackageChangeCategory::Upgrade);

        let sdk_installed = installed_map(&[("com.vrchat.base", version(3, 9, 0))]);
        let sdk_upgrade = TauriPackageChange::InstallNew(Box::new(base_info(
            "com.vrchat.base",
            version(3, 10, 0),
        )));
        let display = categorize_change("com.vrchat.base", &sdk_upgrade, &sdk_installed);
        assert_eq!(display.category(), PackageChangeCategory::UpgradeMajor);
    }

    /// An installed package moving to an older version: downgrade; the
    /// same version: reinstall.
    #[test]
    fn categorizes_downgrade_and_reinstall() {
        let installed = installed_map(&[("com.example.pkg", version(1, 1, 0))]);
        let downgrade = TauriPackageChange::InstallNew(Box::new(base_info(
            "com.example.pkg",
            version(1, 0, 0),
        )));
        assert_eq!(
            categorize_change("com.example.pkg", &downgrade, &installed).category(),
            PackageChangeCategory::Downgrade
        );
        let reinstall = TauriPackageChange::InstallNew(Box::new(base_info(
            "com.example.pkg",
            version(1, 1, 0),
        )));
        assert_eq!(
            categorize_change("com.example.pkg", &reinstall, &installed).category(),
            PackageChangeCategory::Reinstall
        );
    }

    /// The three removal reasons keep their own labels.
    #[test]
    fn categorizes_removal_reasons() {
        let installed = installed_map(&[("com.example.pkg", version(1, 0, 0))]);
        for (reason, category) in [
            (
                TauriRemoveReason::Requested,
                PackageChangeCategory::UninstallRequested,
            ),
            (
                TauriRemoveReason::Unused,
                PackageChangeCategory::UninstallUnused,
            ),
            (
                TauriRemoveReason::Legacy,
                PackageChangeCategory::UninstallLegacy,
            ),
        ] {
            let change = TauriPackageChange::Remove(reason);
            let display = categorize_change("com.example.pkg", &change, &installed);
            assert_eq!(display.category(), category);
            assert_eq!(display.display_name, "com.example.pkg");
        }
    }

    /// `isUpgradingMajorly`: the first non-zero segment is the major
    /// version; 0.x promotes minor (and patch at 0.0.x); the VRChat SDK
    /// packages treat a minor bump as major (Branding.Breaking.Bumps).
    #[test]
    fn upgrading_majorly_rules() {
        assert!(is_upgrading_majorly(
            "com.example.pkg",
            &version(0, 1, 0),
            &version(0, 2, 0)
        ));
        assert!(is_upgrading_majorly(
            "com.example.pkg",
            &version(0, 0, 1),
            &version(0, 0, 2)
        ));
        assert!(is_upgrading_majorly(
            "com.example.pkg",
            &version(0, 0, 1),
            &version(0, 1, 0)
        ));
        assert!(is_upgrading_majorly(
            "com.example.pkg",
            &version(2, 0, 0),
            &version(3, 0, 0)
        ));
        assert!(!is_upgrading_majorly(
            "com.example.pkg",
            &version(1, 0, 0),
            &version(1, 1, 0)
        ));
        assert!(!is_upgrading_majorly(
            "com.example.pkg",
            &version(1, 1, 0),
            &version(1, 2, 0)
        ));
        assert!(is_upgrading_majorly(
            "com.vrchat.base",
            &version(3, 9, 0),
            &version(3, 10, 0)
        ));
        assert!(!is_upgrading_majorly(
            "com.vrchat.base",
            &version(3, 9, 0),
            &version(3, 9, 1)
        ));
    }

    fn change(id: &str, category: PackageChangeCategory) -> PackageChangeDisplay {
        PackageChangeDisplay {
            package_id: id.to_string(),
            display_name: id.to_string(),
            kind: match category {
                PackageChangeCategory::InstallNew => ChangeKind::InstallNew {
                    version: version(1, 0, 0),
                },
                PackageChangeCategory::UpgradeMajor => ChangeKind::UpgradeMajor {
                    version: version(2, 0, 0),
                    previous_version: version(1, 0, 0),
                },
                PackageChangeCategory::Upgrade => ChangeKind::Upgrade {
                    version: version(1, 1, 0),
                    previous_version: version(1, 0, 0),
                },
                _ => ChangeKind::UninstallRequested,
            },
        }
    }

    /// The dialog lists changes sorted by package id, grouped by category
    /// in the category order.
    #[test]
    fn dialog_ordering_groups_by_category() {
        let changes = vec![
            change("com.b.pkg", PackageChangeCategory::Upgrade),
            change("com.a.pkg", PackageChangeCategory::InstallNew),
            change("com.a.pkg", PackageChangeCategory::Upgrade),
        ];
        let grouped = group_changes_for_dialog(changes);
        let categories: Vec<PackageChangeCategory> =
            grouped.iter().map(|(category, _)| *category).collect();
        assert_eq!(
            categories,
            vec![
                PackageChangeCategory::InstallNew,
                PackageChangeCategory::Upgrade
            ]
        );
        assert_eq!(grouped[0].1.len(), 1);
        assert_eq!(grouped[0].1[0].package_id, "com.a.pkg");
        assert_eq!(
            grouped[1]
                .1
                .iter()
                .map(|c| c.package_id.as_str())
                .collect::<Vec<_>>(),
            vec!["com.a.pkg", "com.b.pkg"]
        );
    }

    /// The warnings: a major upgrade or any conflict makes the change set
    /// need care; kept missing packages make it need the double check.
    #[test]
    fn care_and_double_check_rules() {
        let plain = vec![change("com.a.pkg", PackageChangeCategory::InstallNew)];
        assert!(!needs_care(&plain, &[]));
        assert!(!needs_double_check(&plain, &[], &[]));
        let breaking = vec![change("com.a.pkg", PackageChangeCategory::UpgradeMajor)];
        assert!(needs_care(&breaking, &[]));
        assert!(needs_double_check(&breaking, &[], &[]));
        assert!(needs_double_check(
            &plain,
            &[],
            &[("com.gone.pkg".to_string(), "1.0.0".to_string())]
        ));
    }

    /// Each operation announces its success toast; the install/upgrade
    /// flavors add the incompatible-unity info toast when flagged.
    #[test]
    fn toast_keys_per_operation() {
        let install = RequestedOperation::Install {
            pkg: pkg("com.example.pkg", version(1, 0, 0)),
            has_unity_incompatible_latest: true,
        };
        let toasts = toast_for_operation(&install);
        assert_eq!(toasts.len(), 2);
        assert!(matches!(
            &toasts[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:package installed"
        ));
        assert!(matches!(
            &toasts[1],
            ToastMessage::Info { key }
                if *key ==
                    "projects:manage:toast:the package has newer latest with incompatible unity"
        ));

        let remove = RequestedOperation::Remove {
            display_name: "Example".to_string(),
            package_id: "com.example.pkg".to_string(),
        };
        let toasts = toast_for_operation(&remove);
        assert_eq!(toasts.len(), 1);
        assert!(matches!(
            &toasts[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:package removed"
        ));

        assert!(matches!(
            &toast_for_operation(&RequestedOperation::Resolve)[0],
            ToastMessage::Success { key, .. } if *key == "projects:manage:toast:resolved"
        ));
        assert!(matches!(
            &toast_for_operation(&RequestedOperation::ReinstallAll)[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:all packages reinstalled"
        ));
        let upgrade_all = RequestedOperation::UpgradeAll {
            has_unity_incompatible_latest: false,
            packages: vec![],
            prerelease_preference: TauriPrereleasePreference::FollowSettings,
        };
        let toasts = toast_for_operation(&upgrade_all);
        assert_eq!(toasts.len(), 1);
        assert!(matches!(
            &toasts[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:all packages upgraded"
        ));
        let bulk_removed = RequestedOperation::BulkRemoved {
            package_ids: vec!["a".to_string()],
        };
        assert!(matches!(
            &toast_for_operation(&bulk_removed)[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:selected packages removed"
        ));
        let bulk_reinstalled = RequestedOperation::BulkReinstalled {
            package_ids: vec!["a".to_string()],
        };
        assert!(matches!(
            &toast_for_operation(&bulk_reinstalled)[0],
            ToastMessage::Success { key, .. }
                if *key == "projects:manage:toast:selected packages reinstalled"
        ));
    }

    /// The operation-to-core-command mapping, including reinstall-all's
    /// surprise: it shares `project_resolve` with resolve.
    #[test]
    fn create_changes_command_mapping() {
        assert_eq!(
            create_changes_command(&RequestedOperation::Resolve),
            CreateChangesCommand::Resolve
        );
        assert_eq!(
            create_changes_command(&RequestedOperation::ReinstallAll),
            CreateChangesCommand::Resolve
        );
        assert_eq!(
            create_changes_command(&RequestedOperation::Remove {
                display_name: "n".to_string(),
                package_id: "com.example.pkg".to_string()
            }),
            CreateChangesCommand::RemovePackages {
                names: vec!["com.example.pkg".to_string()]
            }
        );
        assert_eq!(
            create_changes_command(&RequestedOperation::BulkReinstalled {
                package_ids: vec!["a".to_string(), "b".to_string()]
            }),
            CreateChangesCommand::ReinstallPackages {
                package_ids: vec!["a".to_string(), "b".to_string()]
            }
        );
        assert_eq!(
            create_changes_command(&RequestedOperation::Install {
                pkg: pkg("com.example.pkg", version(1, 2, 3)),
                has_unity_incompatible_latest: false
            }),
            CreateChangesCommand::InstallPackages {
                installs: vec![("com.example.pkg".to_string(), "1.2.3".to_string())],
                prerelease_preference: TauriPrereleasePreference::FollowSettings,
            }
        );
        assert_eq!(
            create_changes_command(&RequestedOperation::UpgradeAll {
                has_unity_incompatible_latest: false,
                packages: vec![pkg("com.example.pkg", version(1, 0, 0))],
                prerelease_preference: TauriPrereleasePreference::Stable,
            }),
            CreateChangesCommand::InstallPackages {
                installs: vec![("com.example.pkg".to_string(), "1.0.0".to_string())],
                prerelease_preference: TauriPrereleasePreference::Stable,
            }
        );
    }
}
