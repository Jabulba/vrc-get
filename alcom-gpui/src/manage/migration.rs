/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The manage screen's heavy flows' decision contracts (ticket #015): the
//! Unity-version migration, the copy-project and the backup-project flows.
//!
//! The old UI's sources are:
//! - `vrc-get-gui/app/_main/projects/manage/-unity-migration.tsx` — the
//!   migration flow (`unityVersionChange`) and its dialogs;
//! - `vrc-get-gui/app/_main/projects/manage/-copy-project.tsx` — the
//!   copy-project flow (`copyProject`);
//! - `vrc-get-gui/components/BackupProjectDialog.tsx` — the backup dialog;
//! - `vrc-get-gui/src/commands/project.rs` — the `project_create_backup` and
//!   `project_call_unity_for_migration` commands (the backup format table and
//!   the Unity migration launch arguments).
//!
//! Everything here is the *pure* decision logic — the kind detection, the
//! Unity search, the dialog selection, the launch arguments, the result and
//! failure messages, the progress buffering and the backup/copy naming. The
//! runtime wiring (the background tasks, the dialogs, the actual Unity
//! launch) lives in [`super::view`] and [`super::render`]; the artifact
//! production rides the shared `alcom-core` primitives the old UI calls, so
//! artifact identity comes from core parity.

use alcom_core::operations::project::{TauriMigrateVrcUnityVersion, TauriProjectDetails};
use alcom_core::operations::settings::TauriUnityVersions;

use super::view::{MigrationCard, VRCSDK_UNITY_VERSIONS};
use crate::projects::listing::{compare_unity_version_string, is_china_unity_version};

// ---------------------------------------------------------------------------
// The change-kind decision table (`detectChangeUnityKind`)
// ---------------------------------------------------------------------------

/// The Unity-version change's kind — the old `ChangeUnityKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeUnityKind {
    /// Changing between 'c' releases and non 'c' releases
    /// (`changeChina`: the versions compare equal, so only the China
    /// increment differs).
    ChangeChina,
    DowngradeMajor,
    DowngradePatchOrMinor,
    UpgradePatchOrMinor,
    UpgradeMajor,
}

/// The change-kind detection's result — the old `ChangeUnityData`. A
/// VRChat project additionally carries whether the VRChat SDK supports the
/// target version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeUnityData {
    /// The kind.
    pub kind: ChangeUnityKind,
    /// Whether the project is a VRChat project.
    pub is_vrc: bool,
    /// Whether the VRChat SDK supports the target version (VRChat projects
    /// only; `false` otherwise, mirroring the old discriminated union).
    pub is_target_version_supported_by_vrc: bool,
}

/// The kind detection — `detectChangeUnityKind` in `-unity-migration.tsx`.
/// The versions are known to be valid (the old code's non-null assertions).
pub fn detect_change_unity_kind(
    current_version: &str,
    target_unity_version: &str,
    is_vrc_project: bool,
) -> ChangeUnityData {
    use std::cmp::Ordering;
    // The old code compares the *major* versions to pick the
    // PatchOrMinor/Major bucket; `compareUnityVersionString` ignores the
    // China increment, so the comparison here is on the parsed majors.
    let current_major = unity_major_of(current_version);
    let target_major = unity_major_of(target_unity_version);
    let major_or_minor = if current_major == target_major {
        "PatchOrMinor"
    } else {
        "Major"
    };

    let cmp = compare_unity_version_string(current_version, target_unity_version);
    let kind = match cmp {
        Ordering::Equal => ChangeUnityKind::ChangeChina,
        Ordering::Greater => match major_or_minor {
            "Major" => ChangeUnityKind::DowngradeMajor,
            _ => ChangeUnityKind::DowngradePatchOrMinor,
        },
        _ => match major_or_minor {
            "Major" => ChangeUnityKind::UpgradeMajor,
            _ => ChangeUnityKind::UpgradePatchOrMinor,
        },
    };

    if is_vrc_project {
        ChangeUnityData {
            kind,
            is_vrc: true,
            is_target_version_supported_by_vrc: VRCSDK_UNITY_VERSIONS
                .contains(&target_unity_version),
        }
    } else {
        ChangeUnityData {
            kind,
            is_vrc: false,
            is_target_version_supported_by_vrc: false,
        }
    }
}

/// The major version number of a Unity version string (`parseUnityVersion(v).major`),
/// or `u16::MAX` when it does not parse (the old code's non-null assertion
/// means this only ever sees parseable versions; the sentinel keeps the
/// bucket decision total).
fn unity_major_of(version: &str) -> u16 {
    crate::projects::listing::parse_unity_version_major(version).unwrap_or(u16::MAX)
}

/// The dialog header key — `headerText` in `-unity-migration.tsx`. The
/// "unity migrate" header shows for a VRChat-supported upgrade (patch/minor
/// or major); everything else gets the "change version" header.
pub fn migration_header_key(data: &ChangeUnityData) -> &'static str {
    if data.is_vrc && data.is_target_version_supported_by_vrc {
        match data.kind {
            ChangeUnityKind::UpgradePatchOrMinor | ChangeUnityKind::UpgradeMajor => {
                "projects:manage:dialog:unity migrate header"
            }
            _ => "projects:manage:dialog:unity change version header",
        }
    } else {
        "projects:manage:dialog:unity change version header"
    }
}

// ---------------------------------------------------------------------------
// The Unity search (`findUnityForUnityChange`)
// ---------------------------------------------------------------------------

/// The Unity search's result — the old `FindUnityResult`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindUnityForChange {
    /// The target (or its China alternative) is installed.
    Found {
        /// The matching `(path, version, from_hub)` installations.
        installations: Vec<(String, String, bool)>,
    },
    /// Nothing matches; `install_link` is the Unity Hub link when the target
    /// is one of the recommended versions (the old `installLink`).
    NotFound { install_link: Option<String> },
}

/// The Unity search — `findUnityForUnityChange` in `-unity-migration.tsx`.
/// Exact version matches first; otherwise, when a China variant is allowed
/// and the target is not already a China release, the `${target}c1` China
/// alternative. A miss that matches a recommended version carries its
/// install link.
pub fn find_unity_for_unity_change(
    unity_versions: &TauriUnityVersions,
    target_unity_version: &str,
    may_use_china_variant: bool,
) -> FindUnityForChange {
    let mut found_versions: Vec<(String, String, bool)> = unity_versions
        .unity_paths
        .iter()
        .filter(|(_p, v, _hub)| v == target_unity_version)
        .cloned()
        .collect();

    // if international version not found, try to find china version
    if found_versions.is_empty()
        && may_use_china_variant
        && !is_china_unity_version(target_unity_version)
    {
        let china_version = format!("{target_unity_version}c1");
        found_versions = unity_versions
            .unity_paths
            .iter()
            .filter(|(_p, v, _hub)| *v == china_version)
            .cloned()
            .collect();
    }

    if found_versions.is_empty() {
        if compare_unity_version_string(target_unity_version, &unity_versions.recommended_version)
            == std::cmp::Ordering::Equal
        {
            // This is using link to international version but china version
            // of hub will handle international to china conversion
            return FindUnityForChange::NotFound {
                install_link: Some(unity_versions.install_recommended_version_link.clone()),
            };
        } else if compare_unity_version_string(
            target_unity_version,
            &unity_versions.recommended_6000_0_version,
        ) == std::cmp::Ordering::Equal
        {
            return FindUnityForChange::NotFound {
                install_link: Some(
                    unity_versions
                        .install_recommended_6000_0_version_link
                        .clone(),
                ),
            };
        } else {
            return FindUnityForChange::NotFound { install_link: None };
        }
    }

    FindUnityForChange::Found {
        installations: found_versions,
    }
}

// ---------------------------------------------------------------------------
// The backup-type confirmation dialogs
// ---------------------------------------------------------------------------

/// The backup choice the user makes before the migration — the old
/// `ProjectBackupType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectBackupType {
    /// Migrate in place (`none`).
    None,
    /// Copy the project to a `-Migrated` folder first (`copy`).
    Copy,
    /// Back the project up to an archive first (`backupArchive`).
    BackupArchive,
}

/// Which backup-type confirmation dialog the flow opens — the old
/// `unityVersionChange`'s `backupTypePromise` selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmDialogKind {
    /// `MigrationConfirmMigrationPatchDialog`: a VRChat-supported patch/minor
    /// upgrade offers only "migrate in place".
    Patch,
    /// `MigrationConfirmMigrationDialog`: a VRChat major upgrade offers
    /// backup-and-migrate, migrate-copy and migrate-in-place.
    Migration,
    /// `UnityVersionChange`: everything else offers only "change unity
    /// version" (in place).
    VersionChange,
}

/// The confirmation-dialog selection — the old flow's `switch (data.kind)`
/// gated on `data.isVRC && data.isTargetVersionSupportedByVRC`.
pub fn confirm_dialog_kind(data: &ChangeUnityData) -> ConfirmDialogKind {
    if data.is_vrc && data.is_target_version_supported_by_vrc {
        match data.kind {
            ChangeUnityKind::UpgradePatchOrMinor => ConfirmDialogKind::Patch,
            ChangeUnityKind::UpgradeMajor => ConfirmDialogKind::Migration,
            _ => ConfirmDialogKind::VersionChange,
        }
    } else {
        ConfirmDialogKind::VersionChange
    }
}

/// The backup choices a confirmation dialog offers, per its kind. The old
/// dialogs' footers: `MigrationConfirmMigrationPatchDialog` offers cancel +
/// migrate-in-place; `MigrationConfirmMigrationDialog` offers cancel +
/// backup-and-migrate + migrate-copy + migrate-in-place; `UnityVersionChange`
/// offers cancel + change-unity-version (in place).
pub fn confirm_dialog_backup_choices(kind: ConfirmDialogKind) -> &'static [ProjectBackupType] {
    match kind {
        ConfirmDialogKind::Patch => &[ProjectBackupType::None],
        ConfirmDialogKind::Migration => &[
            ProjectBackupType::BackupArchive,
            ProjectBackupType::Copy,
            ProjectBackupType::None,
        ],
        ConfirmDialogKind::VersionChange => &[ProjectBackupType::None],
    }
}

/// The button a confirmation dialog's backup choice renders as: the label
/// key and the element id, per the old dialogs' footers.
pub fn confirm_dialog_button(
    kind: ConfirmDialogKind,
    choice: ProjectBackupType,
) -> (&'static str, &'static str) {
    match kind {
        ConfirmDialogKind::VersionChange => (
            "projects:button:change unity version",
            "alcom-manage-migration-change",
        ),
        ConfirmDialogKind::Patch | ConfirmDialogKind::Migration => match choice {
            ProjectBackupType::BackupArchive => (
                "projects:button:backup and migrate",
                "alcom-manage-migration-backup",
            ),
            ProjectBackupType::Copy => (
                "projects:button:migrate copy",
                "alcom-manage-migration-copy",
            ),
            ProjectBackupType::None => (
                "projects:button:migrate in-place",
                "alcom-manage-migration-in-place",
            ),
        },
    }
}

// ---------------------------------------------------------------------------
// The VRC migration step + the Unity launch
// ---------------------------------------------------------------------------

/// The VRC SDK migration step the flow runs before launching Unity — the old
/// `projectMigrateVrcUnity` guard. Only a VRChat `upgradeMajor` toward a
/// 2022.x or 6000.0.x target migrates the SDK; everything else is `None`.
pub fn vrc_migration_target(
    data: &ChangeUnityData,
    target_unity_version: &str,
) -> Option<TauriMigrateVrcUnityVersion> {
    if data.is_vrc && data.kind == ChangeUnityKind::UpgradeMajor {
        if target_unity_version.starts_with("2022.") {
            return Some(TauriMigrateVrcUnityVersion::Unity2022);
        } else if target_unity_version.starts_with("6000.0.") {
            return Some(TauriMigrateVrcUnityVersion::Unity6000_0);
        }
    }
    None
}

/// The Unity migration launch arguments — `project_call_unity_for_migration`
/// in `vrc-get-gui/src/commands/project.rs`. The order is load-bearing: it
/// must match the old UI exactly (AC: "invokes Unity with the same arguments
/// and sequencing").
pub fn migration_unity_args(project_dir: &str) -> Vec<String> {
    vec![
        "-quit".to_string(),
        "-batchmode".to_string(),
        "-ignorecompilererrors".to_string(),
        // https://docs.unity3d.com/Manual/EditorCommandLineArguments.html
        "-logFile".to_string(),
        "-".to_string(),
        "-projectPath".to_string(),
        project_dir.to_string(),
    ]
}

// ---------------------------------------------------------------------------
// The finalize result + failure messages
// ---------------------------------------------------------------------------

/// The Unity migration launch's result — the old
/// `TauriCallUnityForMigrationResult`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationFinalizeOutcome {
    /// Unity exited with a non-zero status.
    ExistsWithNonZero { status: String },
    /// Unity finished successfully.
    FinishedSuccessfully,
}

/// The finalize result's toast — the old `finalizeResult` switch. Returns
/// `(is_error, key, unity_major_value)`; the view translates and raises it.
/// `ExistsWithNonZero` is an error toast with no placeholder;
/// `FinishedSuccessfully` is a success toast carrying the target's release
/// stream name (`unityMajorName`).
pub fn migration_finalize_toast(
    outcome: &MigrationFinalizeOutcome,
    target_unity_version: &str,
) -> (bool, &'static str, Option<String>) {
    match outcome {
        MigrationFinalizeOutcome::ExistsWithNonZero { .. } => {
            (true, "projects:toast:unity exits with non-zero", None)
        }
        MigrationFinalizeOutcome::FinishedSuccessfully => (
            false,
            "projects:toast:unity migrated",
            Some(crate::projects::listing::unity_major_name(
                target_unity_version,
            )),
        ),
    }
}

// ---------------------------------------------------------------------------
// The Unity output buffer (`MigrationCallingUnityForMigrationDialog`)
// ---------------------------------------------------------------------------

/// One Unity output line: its trimmed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationOutputLine {
    /// The trimmed line text.
    pub text: String,
}

/// The streaming output buffer — `MigrationCallingUnityForMigrationDialog`'s
/// `lines` state. It keeps the most recent 201 lines (the old
/// `if (prev.length > 200) return [...prev.slice(1), line]`).
#[derive(Clone, Debug, Default)]
pub struct MigrationOutputBuffer {
    lines: Vec<MigrationOutputLine>,
}

impl MigrationOutputBuffer {
    /// The old dialog's cap: 201 retained lines.
    pub const MAX_LINES: usize = 201;

    /// Appends a trimmed line, dropping the oldest once the buffer exceeds
    /// the cap. Returns the retained lines (newest last).
    pub fn push(&mut self, line: &str) -> &[MigrationOutputLine] {
        self.lines.push(MigrationOutputLine {
            text: line.trim().to_string(),
        });
        if self.lines.len() > Self::MAX_LINES {
            // The old `prev.length > 200` (checked before the append) drops
            // one from the front once the buffer would exceed 201, keeping
            // it at 201. After the push, that is `len > MAX_LINES`.
            self.lines.remove(0);
        }
        &self.lines
    }

    /// The retained lines.
    pub fn lines(&self) -> &[MigrationOutputLine] {
        &self.lines
    }
}

// ---------------------------------------------------------------------------
// The backup format (`project_create_backup`)
// ---------------------------------------------------------------------------

/// The backup compression the configured format selects — the old
/// `project_create_backup`'s `match backup_format`. `Default`/`zip-fast` and
/// an unknown format both fall back to fast deflate (the old `_` arm warns
/// and uses `zip-fast`); the returned `bool` is that "unknown format" warn
/// flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupCompression {
    /// async-zip's `Compression::Stored` vs `Compression::Deflate`.
    pub stored: bool,
    /// The deflate level (ignored when `stored`).
    pub level: u8,
    /// Whether the format was unknown (the old `warn!` arm).
    pub unknown: bool,
}

/// The backup format table — `project_create_backup` in
/// `vrc-get-gui/src/commands/project.rs`. The format is lowercased before
/// the match (the old `to_ascii_lowercase`).
pub fn backup_compression(backup_format: &str) -> BackupCompression {
    match backup_format.to_ascii_lowercase().as_str() {
        "zip-store" => BackupCompression {
            stored: true,
            level: 0,
            unknown: false,
        },
        "default" | "zip-fast" => BackupCompression {
            stored: false,
            level: 1,
            unknown: false,
        },
        "zip-best" => BackupCompression {
            stored: false,
            level: 9,
            unknown: false,
        },
        _ => {
            log::warn!("unknown backup format: {backup_format}, using zip-fast");
            BackupCompression {
                stored: false,
                level: 1,
                unknown: true,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The China → international conversion (the China migration card)
// ---------------------------------------------------------------------------

/// The international version of a China version — the old
/// `currentUnity.slice(0, currentUnity.indexOf("c"))`. A version without a
/// `c` is returned unchanged (the old `indexOf` returns -1, and `slice(0, -1)`
/// would drop the last char; the China card only renders for China versions,
/// so this guards the non-China path).
pub fn china_to_international(version: &str) -> String {
    match version.find('c') {
        Some(index) => version[..index].to_string(),
        None => version.to_string(),
    }
}

// ---------------------------------------------------------------------------
// The migration-card requests (the button wiring)
// ---------------------------------------------------------------------------

/// One migration card's request: the card to render plus the target version
/// and the China-variant allowance its button passes to
/// `unityVersionChange` (the old `MigrationCards`' inline `onMigrateRequested`
/// handlers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRequest {
    /// The card the request renders.
    pub card: MigrationCard,
    /// The Unity version the migration targets.
    pub target_version: String,
    /// Whether the Unity search may fall back to the China variant.
    pub may_use_china_variant: bool,
}

/// The migration requests the page renders, in the old order — the old
/// `MigrationCards` body. VRChat projects only. The render side maps
/// these requests to cards.
pub fn migration_requests_for(
    details: &TauriProjectDetails,
    unity_versions: &TauriUnityVersions,
) -> Vec<MigrationRequest> {
    if !super::view::is_vrc_project(details) {
        return Vec::new();
    }
    let current = details.unity_str.as_str();
    let (major, minor) = details.unity;
    let mut requests = Vec::new();

    // for 2019 projects, VRChat recommends migrating to 2022
    if major == 2019 {
        requests.push(MigrationRequest {
            card: MigrationCard::Major {
                current: crate::projects::listing::unity_major_name(current),
                target: crate::projects::listing::unity_major_name(
                    &unity_versions.recommended_version,
                ),
            },
            target_version: unity_versions.recommended_version.clone(),
            may_use_china_variant: true,
        });
    }
    if major == 2022
        && compare_unity_version_string(current, &unity_versions.recommended_version)
            != std::cmp::Ordering::Equal
    {
        requests.push(MigrationRequest {
            card: MigrationCard::Patch {
                major: crate::projects::listing::unity_major_name(
                    &unity_versions.recommended_version,
                ),
            },
            target_version: unity_versions.recommended_version.clone(),
            may_use_china_variant: true,
        });
    }
    if major == 2022 {
        requests.push(MigrationRequest {
            card: MigrationCard::Major {
                current: crate::projects::listing::unity_major_name(current),
                target: crate::projects::listing::unity_major_name(
                    &unity_versions.recommended_6000_0_version,
                ),
            },
            target_version: unity_versions.recommended_6000_0_version.clone(),
            may_use_china_variant: true,
        });
    }
    if major == 6000
        && minor == 0
        && compare_unity_version_string(current, &unity_versions.recommended_6000_0_version)
            != std::cmp::Ordering::Equal
    {
        requests.push(MigrationRequest {
            card: MigrationCard::Patch {
                major: crate::projects::listing::unity_major_name(
                    &unity_versions.recommended_6000_0_version,
                ),
            },
            target_version: unity_versions.recommended_6000_0_version.clone(),
            may_use_china_variant: true,
        });
    }
    if is_china_unity_version(current) {
        requests.push(MigrationRequest {
            card: MigrationCard::China,
            target_version: china_to_international(current),
            may_use_china_variant: false,
        });
    }
    requests
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn unity_versions() -> TauriUnityVersions {
        TauriUnityVersions {
            unity_paths: Vec::new(),
            recommended_version: "2022.3.62f1".to_string(),
            install_recommended_version_link: "https://unitsthunk/2022".to_string(),
            recommended_6000_0_version: "6000.0.38f1".to_string(),
            install_recommended_6000_0_version_link: "https://unitsthunk/6000".to_string(),
        }
    }

    fn details(unity: (u16, u8), unity_str: &str, installed: &[&str]) -> TauriProjectDetails {
        use alcom_core::dto::{TauriBasePackageInfo, TauriVersion};
        TauriProjectDetails {
            unity,
            unity_str: unity_str.to_string(),
            unity_revision: None,
            installed_packages: installed
                .iter()
                .map(|id| {
                    (
                        id.to_string(),
                        TauriBasePackageInfo {
                            name: id.to_string(),
                            display_name: Some(id.to_string()),
                            description: None,
                            keywords: Vec::new(),
                            version: TauriVersion {
                                major: 1,
                                minor: 0,
                                patch: 0,
                                pre: String::new(),
                                build: String::new(),
                            },
                            unity: None,
                            changelog_url: None,
                            documentation_url: None,
                            vpm_dependencies: Vec::new(),
                            legacy_packages: Vec::new(),
                            is_yanked: false,
                        },
                    )
                })
                .collect(),
            should_resolve: false,
            display_name: None,
        }
    }

    #[test]
    fn detect_change_unity_kind_matches_the_old_table() {
        // equal versions (ignoring the China increment) → changeChina
        assert_eq!(
            detect_change_unity_kind("2022.3.62f1", "2022.3.62f1c1", false).kind,
            ChangeUnityKind::ChangeChina
        );
        // current > target → downgrade; the major bucket picks Major/Minor
        assert_eq!(
            detect_change_unity_kind("2022.3.62f1", "2022.3.50f1", false).kind,
            ChangeUnityKind::DowngradePatchOrMinor
        );
        assert_eq!(
            detect_change_unity_kind("2022.3.62f1", "2019.4.31f1", false).kind,
            ChangeUnityKind::DowngradeMajor
        );
        // current < target → upgrade
        assert_eq!(
            detect_change_unity_kind("2019.4.31f1", "2022.3.62f1", false).kind,
            ChangeUnityKind::UpgradeMajor
        );
        assert_eq!(
            detect_change_unity_kind("2022.3.50f1", "2022.3.62f1", false).kind,
            ChangeUnityKind::UpgradePatchOrMinor
        );
    }

    #[test]
    fn detect_change_unity_kind_carries_the_vrc_support_flag() {
        let vrc = detect_change_unity_kind("2019.4.31f1", "2022.3.22f1", true);
        assert!(vrc.is_vrc);
        // 2022.3.22f1 is in VRCSDK_UNITY_VERSIONS
        assert!(vrc.is_target_version_supported_by_vrc);

        let unsupported = detect_change_unity_kind("2019.4.31f1", "2022.3.99f1", true);
        assert!(!unsupported.is_target_version_supported_by_vrc);

        let other = detect_change_unity_kind("2019.4.31f1", "2022.3.22f1", false);
        assert!(!other.is_vrc);
        assert!(!other.is_target_version_supported_by_vrc);
    }

    #[test]
    fn migration_header_key_follows_the_old_rule() {
        let supported_upgrade = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(
            migration_header_key(&supported_upgrade),
            "projects:manage:dialog:unity migrate header"
        );

        let supported_patch = ChangeUnityData {
            kind: ChangeUnityKind::UpgradePatchOrMinor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(
            migration_header_key(&supported_patch),
            "projects:manage:dialog:unity migrate header"
        );

        // unsupported, downgrade, or non-VRC → change version header
        let downgrade = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: true,
            is_target_version_supported_by_vrc: false,
        };
        assert_eq!(
            migration_header_key(&downgrade),
            "projects:manage:dialog:unity change version header"
        );
        let non_vrc = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: false,
            is_target_version_supported_by_vrc: false,
        };
        assert_eq!(
            migration_header_key(&non_vrc),
            "projects:manage:dialog:unity change version header"
        );
    }

    #[test]
    fn find_unity_matches_exact_then_china() {
        let mut versions = unity_versions();
        versions.unity_paths = vec![
            (
                "/opt/unity/2022".to_string(),
                "2022.3.62f1".to_string(),
                false,
            ),
            (
                "/opt/unity/china".to_string(),
                "2022.3.62f1c1".to_string(),
                true,
            ),
        ];

        // exact match wins
        match find_unity_for_unity_change(&versions, "2022.3.62f1", true) {
            FindUnityForChange::Found { installations } => {
                assert_eq!(installations.len(), 1);
                assert_eq!(installations[0].1, "2022.3.62f1");
            }
            other => panic!("expected Found, got {other:?}"),
        }

        // China-only install but the variant is off → no c1 fallback; the
        // target equals the recommended version, so the miss carries its link.
        let china_only = TauriUnityVersions {
            unity_paths: vec![(
                "/opt/unity/china".to_string(),
                "2022.3.62f1c1".to_string(),
                true,
            )],
            ..unity_versions()
        };
        match find_unity_for_unity_change(&china_only, "2022.3.62f1", false) {
            FindUnityForChange::NotFound { install_link } => {
                assert_eq!(install_link.as_deref(), Some("https://unitsthunk/2022"));
            }
            other => panic!("expected NotFound (china variant off), got {other:?}"),
        }
        // with a China-only install and the variant allowed, c1 matches
        match find_unity_for_unity_change(&china_only, "2022.3.62f1", true) {
            FindUnityForChange::Found { installations } => {
                assert_eq!(installations[0].1, "2022.3.62f1c1");
            }
            other => panic!("expected Found via c1, got {other:?}"),
        }
        // a target that is already China never gets the c1 suffix
        match find_unity_for_unity_change(&china_only, "2022.3.62f1c1", true) {
            FindUnityForChange::Found { installations } => {
                assert_eq!(installations[0].1, "2022.3.62f1c1");
            }
            other => panic!("expected exact China match, got {other:?}"),
        }
    }

    #[test]
    fn find_unity_not_found_carries_the_recommended_install_link() {
        let versions = unity_versions();
        // target == recommended → the recommended install link
        match find_unity_for_unity_change(&versions, "2022.3.62f1", false) {
            FindUnityForChange::NotFound { install_link } => {
                assert_eq!(install_link.as_deref(), Some("https://unitsthunk/2022"));
            }
            other => panic!("expected NotFound, got {other:?}"),
        }
        // target == recommended 6000.0 → its link
        match find_unity_for_unity_change(&versions, "6000.0.38f1", false) {
            FindUnityForChange::NotFound { install_link } => {
                assert_eq!(install_link.as_deref(), Some("https://unitsthunk/6000"));
            }
            other => panic!("expected NotFound, got {other:?}"),
        }
        // an arbitrary missing version → no link
        match find_unity_for_unity_change(&versions, "2021.3.0f1", false) {
            FindUnityForChange::NotFound { install_link } => {
                assert_eq!(install_link, None);
            }
            other => panic!("expected NotFound, got {other:?}"),
        }
    }

    #[test]
    fn confirm_dialog_kind_follows_the_old_selection() {
        let vrc_supported_major = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(
            confirm_dialog_kind(&vrc_supported_major),
            ConfirmDialogKind::Migration
        );

        let vrc_supported_patch = ChangeUnityData {
            kind: ChangeUnityKind::UpgradePatchOrMinor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(
            confirm_dialog_kind(&vrc_supported_patch),
            ConfirmDialogKind::Patch
        );

        // VRC but unsupported → version change
        let vrc_unsupported = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: true,
            is_target_version_supported_by_vrc: false,
        };
        assert_eq!(
            confirm_dialog_kind(&vrc_unsupported),
            ConfirmDialogKind::VersionChange
        );

        // non-VRC → version change
        let other = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: false,
            is_target_version_supported_by_vrc: false,
        };
        assert_eq!(
            confirm_dialog_kind(&other),
            ConfirmDialogKind::VersionChange
        );

        // the choice sets
        assert_eq!(
            confirm_dialog_backup_choices(ConfirmDialogKind::Patch),
            &[ProjectBackupType::None]
        );
        assert_eq!(
            confirm_dialog_backup_choices(ConfirmDialogKind::Migration),
            &[
                ProjectBackupType::BackupArchive,
                ProjectBackupType::Copy,
                ProjectBackupType::None
            ]
        );
        assert_eq!(
            confirm_dialog_backup_choices(ConfirmDialogKind::VersionChange),
            &[ProjectBackupType::None]
        );

        // Each offered choice maps to the old dialog's footer button.
        assert_eq!(
            confirm_dialog_button(ConfirmDialogKind::Patch, ProjectBackupType::None),
            (
                "projects:button:migrate in-place",
                "alcom-manage-migration-in-place"
            )
        );
        assert_eq!(
            confirm_dialog_button(
                ConfirmDialogKind::Migration,
                ProjectBackupType::BackupArchive
            ),
            (
                "projects:button:backup and migrate",
                "alcom-manage-migration-backup"
            )
        );
        assert_eq!(
            confirm_dialog_button(ConfirmDialogKind::Migration, ProjectBackupType::Copy),
            (
                "projects:button:migrate copy",
                "alcom-manage-migration-copy"
            )
        );
        assert_eq!(
            confirm_dialog_button(ConfirmDialogKind::Migration, ProjectBackupType::None),
            (
                "projects:button:migrate in-place",
                "alcom-manage-migration-in-place"
            )
        );
        assert_eq!(
            confirm_dialog_button(ConfirmDialogKind::VersionChange, ProjectBackupType::None),
            (
                "projects:button:change unity version",
                "alcom-manage-migration-change"
            )
        );
    }

    #[test]
    fn vrc_migration_target_matches_the_old_guard() {
        let upgrade_major = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(
            vrc_migration_target(&upgrade_major, "2022.3.62f1"),
            Some(TauriMigrateVrcUnityVersion::Unity2022)
        );
        assert_eq!(
            vrc_migration_target(&upgrade_major, "6000.0.38f1"),
            Some(TauriMigrateVrcUnityVersion::Unity6000_0)
        );
        // a non-2022/6000.0 target does not migrate
        assert_eq!(vrc_migration_target(&upgrade_major, "2021.3.0f1"), None);

        // not an upgradeMajor → no migration
        let patch = ChangeUnityData {
            kind: ChangeUnityKind::UpgradePatchOrMinor,
            is_vrc: true,
            is_target_version_supported_by_vrc: true,
        };
        assert_eq!(vrc_migration_target(&patch, "2022.3.62f1"), None);

        // non-VRC → no migration
        let other = ChangeUnityData {
            kind: ChangeUnityKind::UpgradeMajor,
            is_vrc: false,
            is_target_version_supported_by_vrc: false,
        };
        assert_eq!(vrc_migration_target(&other, "2022.3.62f1"), None);
    }

    #[test]
    fn migration_unity_args_match_the_old_command() {
        assert_eq!(
            migration_unity_args("/home/tester/Projects/AvatarWorld"),
            vec![
                "-quit",
                "-batchmode",
                "-ignorecompilererrors",
                "-logFile",
                "-",
                "-projectPath",
                "/home/tester/Projects/AvatarWorld",
            ]
        );
    }

    #[test]
    fn migration_finalize_toast_maps_the_old_switch() {
        let (is_error, key, unity_major) = migration_finalize_toast(
            &MigrationFinalizeOutcome::ExistsWithNonZero {
                status: "exit status: 1".to_string(),
            },
            "2022.3.62f1",
        );
        assert!(is_error);
        assert_eq!(key, "projects:toast:unity exits with non-zero");
        assert_eq!(unity_major, None);

        let (is_error, key, unity_major) = migration_finalize_toast(
            &MigrationFinalizeOutcome::FinishedSuccessfully,
            "6000.0.38f1",
        );
        assert!(!is_error);
        assert_eq!(key, "projects:toast:unity migrated");
        assert_eq!(unity_major.as_deref(), Some("6.0"));
    }

    #[test]
    fn output_buffer_caps_at_201() {
        let mut buffer = MigrationOutputBuffer::default();
        for i in 0..250 {
            buffer.push(&format!("line {i}"));
        }
        assert_eq!(buffer.lines().len(), MigrationOutputBuffer::MAX_LINES);
        // the oldest retained is line 50 (250 - 201 + 1)
        assert_eq!(buffer.lines().first().unwrap().text, "line 49");
        assert_eq!(buffer.lines().last().unwrap().text, "line 249");
    }

    #[test]
    fn output_buffer_trims_the_line() {
        let mut buffer = MigrationOutputBuffer::default();
        buffer.push("  padded line  ");
        assert_eq!(buffer.lines()[0].text, "padded line");
    }

    #[test]
    fn backup_compression_matches_the_old_table() {
        assert!(backup_compression("zip-store").stored);
        assert!(!backup_compression("zip-store").unknown);

        let default = backup_compression("default");
        assert!(!default.stored);
        assert_eq!(default.level, 1);
        assert!(!default.unknown);

        let fast = backup_compression("zip-fast");
        assert_eq!(fast.level, 1);

        let best = backup_compression("zip-best");
        assert!(!best.stored);
        assert_eq!(best.level, 9);

        // the format is lowercased before the match
        assert_eq!(backup_compression("ZIP-BEST").level, 9);

        // unknown → zip-fast fallback + warn flag
        let unknown = backup_compression("tar-gzip");
        assert!(!unknown.stored);
        assert_eq!(unknown.level, 1);
        assert!(unknown.unknown);
    }

    #[test]
    fn china_to_international_strips_the_china_suffix() {
        assert_eq!(china_to_international("2022.3.62f1c1"), "2022.3.62f1");
        assert_eq!(china_to_international("2022.3.6f1c2"), "2022.3.6f1");
        // no 'c' → unchanged
        assert_eq!(china_to_international("2022.3.62f1"), "2022.3.62f1");
    }

    #[test]
    fn migration_requests_for_matches_the_old_ui() {
        let unity_versions = unity_versions();

        // 2019 → the 2022 major card, target = recommended, china allowed
        let legacy = details((2019, 4), "2019.4.31f1", &["com.vrchat.base"]);
        let requests = migration_requests_for(&legacy, &unity_versions);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].target_version, "2022.3.62f1");
        assert!(requests[0].may_use_china_variant);
        assert_eq!(
            requests[0].card,
            MigrationCard::Major {
                current: "2019".to_string(),
                target: "2022".to_string()
            }
        );

        // china variant → the China card, target = international, no china
        let china = details((2022, 3), "2022.3.62f1c1", &["com.vrchat.base"]);
        let requests = migration_requests_for(&china, &unity_versions);
        let china_request = requests.last().unwrap();
        assert_eq!(china_request.target_version, "2022.3.62f1");
        assert!(!china_request.may_use_china_variant);
        assert_eq!(china_request.card, MigrationCard::China);

        // non-VRChat → nothing
        let other = details((2022, 3), "2022.3.62f1", &["com.example.other"]);
        assert!(migration_requests_for(&other, &unity_versions).is_empty());
    }
}
