/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The package-list row model (ticket #014): the port of the old UI's
//! `combinePackagesAndProjectDetails`
//! (`vrc-get-gui/app/_main/projects/manage/-collect-package-row-info.ts`).
//!
//! The function folds the repository package cache and the project's
//! installed packages into one row per package id, carrying everything the
//! list renders: the display name/description/keywords of the newest known
//! version, the Unity-compatible/incompatible version buckets (newest
//! first), the source visibility, the installed version (with its yanked
//! flag), and the latest/stable/non-breaking-stable "latest info" the
//! Installed/Latest columns and the upgrade buttons read.
//!
//! The port keeps the old UI's observable rules exactly — including its
//! quirks — because the parity gate compares against the old UI's
//! baselines: installed rows sort first, the avatars/worlds SDK exclusion
//! cascades to dependants, legacy packages of installed packages are
//! dropped, and hidden repositories contribute sources but never versions.

use std::cmp::Ordering;
use std::collections::HashSet;

use alcom_core::dto::{TauriBasePackageInfo, TauriPackage, TauriPackageSource, TauriVersion};
use alcom_core::operations::packages::TauriUserRepository;
use alcom_core::operations::project::TauriProjectDetails;

use super::changes::is_upgrading_majorly;

/// The VRChat SDK package ids the old UI treats specially
/// (`vrc-get-gui/lib/constants.ts` `VRCSDK_PACKAGES`).
pub const VRCSDK_PACKAGES: [&str; 3] =
    ["com.vrchat.avatars", "com.vrchat.worlds", "com.vrchat.base"];

/// The "latest version" state of a row: absent, the newest Unity-compatible
/// version, or that version when the installed one is older than it (the
/// Latest column renders the upgrade button only in the upgradable case).
#[derive(Debug, Clone)]
pub enum PackageLatestInfo {
    /// No Unity-compatible version exists in the cache.
    None,
    /// The newest Unity-compatible package, and whether a newer version
    /// exists that the project's Unity cannot run.
    Contains {
        pkg: TauriPackage,
        has_unity_incompatible_latest: bool,
    },
    /// [`PackageLatestInfo::Contains`] with the installed version older
    /// than the newest compatible one.
    Upgradable {
        pkg: TauriPackage,
        has_unity_incompatible_latest: bool,
    },
}

impl PackageLatestInfo {
    /// The package behind the info, when there is one.
    pub fn pkg(&self) -> Option<&TauriPackage> {
        match self {
            Self::None => None,
            Self::Contains { pkg, .. } | Self::Upgradable { pkg, .. } => Some(pkg),
        }
    }

    /// Whether a newer latest exists that Unity cannot run.
    pub fn has_unity_incompatible_latest(&self) -> bool {
        match self {
            Self::None => false,
            Self::Contains {
                has_unity_incompatible_latest,
                ..
            }
            | Self::Upgradable {
                has_unity_incompatible_latest,
                ..
            } => *has_unity_incompatible_latest,
        }
    }

    /// Whether the latest info carries a stable version (no pre tag).
    pub fn is_stable(&self) -> bool {
        self.pkg()
            .is_some_and(|pkg| pkg.base.version.pre.is_empty())
    }
}

/// A changelog/documentation link plus the version it came from; a `null`
/// source means the installed package provided it, which outranks every
/// repository version (the old `setUrlInfo`'s null-source fast path).
#[derive(Debug, Clone)]
pub struct UrlInfo {
    /// The link itself (already checked http/https by the DTO).
    pub url: String,
    /// The version the link came from, `None` for the installed package.
    pub source: Option<TauriVersion>,
}

/// The installed-package info of a row.
#[derive(Debug, Clone)]
pub struct InstalledInfo {
    /// The version installed in the project.
    pub version: TauriVersion,
    /// Whether the installed version is yanked: its own manifest says so,
    /// or the repository cache yanks the same version.
    pub yanked: bool,
}

/// One package-list row: everything the old UI's `PackageListCard` renders
/// per package id.
#[derive(Debug, Clone)]
pub struct PackageRowInfo {
    /// The package id (`com.vrchat.base`, …).
    pub id: String,
    /// The version whose metadata the row's display fields came from.
    pub info_source: TauriVersion,
    /// The display name: the newest known version's, the id as fallback.
    pub display_name: String,
    /// The description of the newest known version.
    pub description: String,
    /// The keywords/aliases of the newest known version (plus the
    /// installed package's, prefixed, once installed).
    pub keywords: Vec<String>,
    /// Versions the project's Unity can run, newest first.
    pub unity_compatible: Vec<(String, TauriPackage)>,
    /// Versions the project's Unity cannot run, newest first.
    pub unity_incompatible: Vec<(String, TauriPackage)>,
    /// Every repository providing the package, in insertion order
    /// (hidden repositories included).
    pub sources: Vec<String>,
    /// Whether any repository provides the package, hidden ones included.
    pub is_there_source: bool,
    /// The visible subset of [`PackageRowInfo::sources`], insertion order.
    pub visible_sources: Vec<String>,
    /// The installed version, when the project has one.
    pub installed: Option<InstalledInfo>,
    /// The newest Unity-compatible version.
    pub latest: PackageLatestInfo,
    /// The newest stable Unity-compatible version.
    pub stable_latest: PackageLatestInfo,
    /// The newest stable version that is not a major upgrade of the
    /// installed one.
    pub non_breaking_stable_latest: PackageLatestInfo,
    /// The changelog link, if any.
    pub changelog_url: Option<UrlInfo>,
    /// The documentation link, if any.
    pub documentation_url: Option<UrlInfo>,
}

impl PackageRowInfo {
    /// Whether the row renders in the main list (the old list skips rows
    /// whose sources are all hidden and that are not installed).
    pub fn is_listed(&self) -> bool {
        !(self.visible_sources.is_empty() && self.is_there_source && self.installed.is_none())
    }

    /// Whether the row is hidden behind the "Hidden Packages" disclosure.
    pub fn is_hidden(&self) -> bool {
        !self.is_listed()
    }
}

/// Compares two versions exactly like the old UI's `compareVersion`
/// (`vrc-get-gui/lib/version.ts`): major, minor, patch, then the semver
/// prerelease identifiers; build metadata is ignored.
pub fn compare_version(a: &TauriVersion, b: &TauriVersion) -> Ordering {
    use Ordering::*;
    a.major
        .cmp(&b.major)
        .then_with(|| a.minor.cmp(&b.minor))
        .then_with(|| a.patch.cmp(&b.patch))
        .then_with(|| {
            // fast path: exactly the same prerelease
            if a.pre == b.pre {
                return Equal;
            }
            // if either has no prerelease, it comes later
            if a.pre.is_empty() {
                return Greater;
            }
            if b.pre.is_empty() {
                return Less;
            }
            let a_prerelease: Vec<&str> = a.pre.split('.').collect();
            let b_prerelease: Vec<&str> = b.pre.split('.').collect();
            for (a_segment, b_segment) in a_prerelease.iter().zip(b_prerelease.iter()) {
                let cmp = compare_prerelease_segment(a_segment, b_segment);
                if cmp != Equal {
                    return cmp;
                }
            }
            a_prerelease.len().cmp(&b_prerelease.len())
        })
}

/// Compares one prerelease dot-segment like the old UI's
/// `comparePrereleaseSegment`: numeric identifiers compare by value and
/// rank below alphanumeric ones; everything else compares byte-wise.
fn compare_prerelease_segment(a: &str, b: &str) -> Ordering {
    use Ordering::*;
    if a == b {
        return Equal;
    }
    let a_is_num = a.bytes().all(|byte| byte.is_ascii_digit());
    let b_is_num = b.bytes().all(|byte| byte.is_ascii_digit());
    match (a_is_num, b_is_num) {
        (true, true) => {
            // The old UI parses with `Number.parseInt`; the digit-only
            // check above guarantees the parse succeeds.
            let a_num = a.parse::<u128>().expect("digit-only segment");
            let b_num = b.parse::<u128>().expect("digit-only segment");
            a_num.cmp(&b_num)
        }
        // numeric identifiers rank below alphanumeric ones
        (true, false) => Less,
        (false, true) => Greater,
        (false, false) => a.cmp(b),
    }
}

/// Formats a version like the old UI's `toVersionString`:
/// `major.minor.patch[-pre][+build]`.
pub fn to_version_string(version: &TauriVersion) -> String {
    let mut s = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if !version.pre.is_empty() {
        s.push('-');
        s.push_str(&version.pre);
    }
    if !version.build.is_empty() {
        s.push('+');
        s.push_str(&version.build);
    }
    s
}

/// Folds the package cache and the project details into the rows, exactly
/// like the old UI's `combinePackagesAndProjectDetails`.
#[allow(clippy::too_many_arguments)]
pub fn combine_packages_and_project_details(
    packages: &[TauriPackage],
    project: Option<&TauriProjectDetails>,
    hidden_repositories: &[String],
    hide_local_user_packages: bool,
    defined_repositories: &[TauriUserRepository],
    show_prerelease_packages: bool,
) -> Vec<PackageRowInfo> {
    let hidden_repositories: HashSet<&str> =
        hidden_repositories.iter().map(String::as_str).collect();

    // Bucket the repository cache the way the old fold does: yanked
    // versions only feed the yanked flag, prereleases only join with the
    // setting on, and user/hidden-repository packages go to own buckets.
    let mut yanked_versions: HashSet<(String, String)> = HashSet::new();
    // Ordered like a JS Map: insertion order, first occurrence wins.
    let mut packages_per_repository: Vec<(String, Vec<TauriPackage>)> = Vec::new();
    let mut hidden_packages_per_repository: Vec<(String, Vec<TauriPackage>)> = Vec::new();
    let mut user_packages: Vec<TauriPackage> = Vec::new();
    let mut hidden_user_packages: Vec<TauriPackage> = Vec::new();
    for pkg in packages {
        if !show_prerelease_packages && !pkg.base.version.pre.is_empty() {
            continue;
        }
        if pkg.base.is_yanked {
            yanked_versions.insert((pkg.base.name.clone(), to_version_string(&pkg.base.version)));
            continue;
        }
        match &pkg.source {
            TauriPackageSource::LocalUser => {
                if hide_local_user_packages {
                    hidden_user_packages.push(pkg.clone());
                } else {
                    user_packages.push(pkg.clone());
                }
            }
            TauriPackageSource::Remote { id, .. } => {
                let buckets = if hidden_repositories.contains(id.as_str()) {
                    &mut hidden_packages_per_repository
                } else {
                    &mut packages_per_repository
                };
                match buckets.iter_mut().find(|(repository, _)| repository == id) {
                    Some((_, packages)) => packages.push(pkg.clone()),
                    None => buckets.push((id.clone(), vec![pkg.clone()])),
                }
            }
        }
    }

    let mut table: Vec<PackageRowInfo> = Vec::new();
    let project_unity = project.map(|project| project.unity);
    let add = |pkg: &TauriPackage, table: &mut Vec<PackageRowInfo>| {
        add_package(
            table,
            pkg,
            project_unity,
            &hidden_repositories,
            hide_local_user_packages,
        );
    };

    // predefined repositories, in the old UI's fixed order
    for repository in ["com.vrchat.repos.official", "com.vrchat.repos.curated"] {
        if let Some(packages) = take_repository(&mut packages_per_repository, repository) {
            for pkg in &packages {
                add(pkg, &mut table);
            }
        }
    }
    for pkg in &user_packages {
        add(pkg, &mut table);
    }
    for pkg in &hidden_user_packages {
        // hidden user packages contribute their source name only
        let row = get_row_info(&mut table, &pkg.base);
        row.is_there_source = true;
        push_unique(&mut row.sources, "User".to_string());
    }
    // defined repositories, in the settings' order
    for repository in defined_repositories {
        if let Some(packages) = take_repository(&mut packages_per_repository, &repository.id) {
            for pkg in &packages {
                add(pkg, &mut table);
            }
        }
    }
    // in case a repository is not defined: the remainder, insertion order
    for (_, packages) in packages_per_repository {
        for pkg in &packages {
            add(pkg, &mut table);
        }
    }
    // hidden repositories: sources only, never versions
    for (_, packages) in hidden_packages_per_repository {
        for pkg in &packages {
            let row = get_row_info(&mut table, &pkg.base);
            row.is_there_source = true;
            if let TauriPackageSource::Remote { display_name, .. } = &pkg.source {
                push_unique(&mut row.sources, display_name.clone());
            }
        }
    }

    // sort versions newest first
    for row in &mut table {
        row.unity_compatible
            .sort_by(|a, b| compare_version(&a.1.base.version, &b.1.base.version).reverse());
        row.unity_incompatible
            .sort_by(|a, b| compare_version(&a.1.base.version, &b.1.base.version).reverse());
    }

    // set latest info
    for row in &mut table {
        let latest_package = row.unity_compatible.first().map(|(_, pkg)| pkg.clone());
        if let Some(latest_package) = latest_package {
            let has_unity_incompatible_latest =
                row.unity_incompatible
                    .first()
                    .is_some_and(|(_, incompatible)| {
                        compare_version(&latest_package.base.version, &incompatible.base.version)
                            == Ordering::Less
                    });
            row.latest = PackageLatestInfo::Contains {
                pkg: latest_package.clone(),
                has_unity_incompatible_latest,
            };
            row.stable_latest = find_stable_latest(row, &|_| true);
            row.non_breaking_stable_latest = row.stable_latest.clone();
        }
    }

    // set installed info
    if let Some(project) = project {
        for (_, pkg) in &project.installed_packages {
            let row = get_row_info(&mut table, pkg);
            set_url_info(&mut row.changelog_url, pkg.changelog_url.clone(), None);
            set_url_info(
                &mut row.documentation_url,
                pkg.documentation_url.clone(),
                None,
            );
            // if installed, use the installed version to get the display name
            row.display_name = pkg.display_name.clone().unwrap_or_else(|| pkg.name.clone());
            let mut keywords = pkg.keywords.clone();
            keywords.extend(row.keywords.iter().cloned());
            row.keywords = keywords;
            row.installed = Some(InstalledInfo {
                version: pkg.version.clone(),
                yanked: pkg.is_yanked
                    || yanked_versions
                        .contains(&(pkg.name.clone(), to_version_string(&pkg.version))),
            });
            row.is_there_source = true;

            // if we have the latest version, check if it's upgradable
            flip_to_upgradable(&mut row.latest, &pkg.version);
            flip_to_upgradable(&mut row.stable_latest, &pkg.version);

            let non_breaking_stable_latest = find_stable_latest(row, &|candidate| {
                !is_upgrading_majorly(&pkg.name, &pkg.version, &candidate.base.version)
            });
            // The old UI flips when `compareVersion(pkg.version,
            // nonBreakingStableLatest.pkg.version) < 0` — installed
            // older than the non-breaking latest (its
            // `-collect-package-row-info.ts`). `Ordering::Less` is the
            // smallest ordering, so the comparison is equality, not
            // `<`.
            row.non_breaking_stable_latest =
                if !matches!(non_breaking_stable_latest, PackageLatestInfo::None)
                    && compare_version(
                        &pkg.version,
                        &non_breaking_stable_latest
                            .pkg()
                            .expect("not None")
                            .base
                            .version,
                    ) == Ordering::Less
                {
                    match non_breaking_stable_latest {
                        PackageLatestInfo::Contains {
                            pkg,
                            has_unity_incompatible_latest,
                        } => PackageLatestInfo::Upgradable {
                            pkg,
                            has_unity_incompatible_latest,
                        },
                        unchanged => unchanged,
                    }
                } else {
                    non_breaking_stable_latest
                };
        }
    }

    // if either avatars or worlds sdk is installed, remove the packages
    // for the other SDK — and every dependant, recursively.
    let is_avatars_sdk_installed = table
        .iter()
        .find(|row| row.id == "com.vrchat.avatars")
        .is_some_and(|row| row.installed.is_some());
    let is_worlds_sdk_installed = table
        .iter()
        .find(|row| row.id == "com.vrchat.worlds")
        .is_some_and(|row| row.installed.is_some());
    if is_avatars_sdk_installed != is_worlds_sdk_installed {
        // collect dependant packages: dependency id → dependants that
        // declare it through their latest version
        let mut dependant_packages: Vec<(String, Vec<String>)> = Vec::new();
        for row in &table {
            if let Some(latest_package) = row.latest.pkg() {
                for dependency in &latest_package.base.vpm_dependencies {
                    match dependant_packages
                        .iter_mut()
                        .find(|(dependency_id, _)| dependency_id == dependency)
                    {
                        Some((_, dependants)) => {
                            if !dependants.contains(&row.id) {
                                dependants.push(row.id.clone());
                            }
                        }
                        None => dependant_packages.push((dependency.clone(), vec![row.id.clone()])),
                    }
                }
            }
        }

        let mut to_remove = vec![
            if is_avatars_sdk_installed {
                "com.vrchat.worlds"
            } else {
                "com.vrchat.avatars"
            }
            .to_string(),
        ];

        // update forAvatars and forWorlds recursively
        while let Some(pkg_id) = to_remove.pop() {
            let Some(position) = table.iter().position(|row| row.id == pkg_id) else {
                continue;
            };
            if table[position].installed.is_some() {
                continue;
            }
            let dependants = dependant_packages
                .iter()
                .find(|(dependency, _)| *dependency == pkg_id)
                .map(|(_, dependants)| dependants.clone())
                .unwrap_or_default();
            table.remove(position);
            to_remove.extend(dependants);
        }
    }

    // legacy packages of installed packages are dropped from the list
    if let Some(project) = project {
        for (_, pkg) in &project.installed_packages {
            for legacy_package in &pkg.legacy_packages {
                let Some(position) = table.iter().position(|row| row.id == *legacy_package) else {
                    continue;
                };
                if table[position].installed.is_some() {
                    continue;
                }
                table.remove(position);
            }
        }
    }

    // put installed first (stable, like the old UI's sort)
    table.sort_by_key(|row| std::cmp::Reverse(row.installed.is_some()));
    table
}

/// Removes and returns one repository's package list, keeping the
/// insertion order of the remainder (the old UI's `Map.delete`).
fn take_repository(
    packages_per_repository: &mut Vec<(String, Vec<TauriPackage>)>,
    id: &str,
) -> Option<Vec<TauriPackage>> {
    let position = packages_per_repository
        .iter()
        .position(|(repository, _)| repository == id)?;
    Some(packages_per_repository.remove(position).1)
}

/// The row of `pkg`, created on first sight exactly like the old
/// `getRowInfo`: the display fields come from the first package seen.
fn get_row_info<'a>(
    table: &'a mut Vec<PackageRowInfo>,
    pkg: &TauriBasePackageInfo,
) -> &'a mut PackageRowInfo {
    if let Some(position) = table.iter().position(|row| row.id == pkg.name) {
        &mut table[position]
    } else {
        table.push(PackageRowInfo {
            id: pkg.name.clone(),
            info_source: pkg.version.clone(),
            display_name: pkg.display_name.clone().unwrap_or_else(|| pkg.name.clone()),
            description: pkg.description.clone().unwrap_or_default(),
            keywords: pkg.keywords.clone(),
            unity_compatible: Vec::new(),
            unity_incompatible: Vec::new(),
            sources: Vec::new(),
            is_there_source: false,
            visible_sources: Vec::new(),
            installed: None,
            latest: PackageLatestInfo::None,
            stable_latest: PackageLatestInfo::None,
            non_breaking_stable_latest: PackageLatestInfo::None,
            changelog_url: None,
            documentation_url: None,
        });
        table.last_mut().expect("just pushed")
    }
}

/// Folds one repository (or user) package into its row: sources, URLs,
/// the newest version's display fields, and the Unity buckets.
fn add_package(
    table: &mut Vec<PackageRowInfo>,
    pkg: &TauriPackage,
    project_unity: Option<(u16, u8)>,
    hidden_repositories: &HashSet<&str>,
    hide_local_user_packages: bool,
) {
    let row = get_row_info(table, &pkg.base);
    row.is_there_source = true;
    set_url_info(
        &mut row.changelog_url,
        pkg.base.changelog_url.clone(),
        Some(pkg.base.version.clone()),
    );
    set_url_info(
        &mut row.documentation_url,
        pkg.base.documentation_url.clone(),
        Some(pkg.base.version.clone()),
    );
    if compare_version(&pkg.base.version, &row.info_source) == Ordering::Greater {
        // use display name from the latest version
        row.info_source = pkg.base.version.clone();
        row.display_name = pkg
            .base
            .display_name
            .clone()
            .unwrap_or_else(|| pkg.base.name.clone());
        // the old UI keeps the current description when the newer
        // version's is null or empty
        let description = pkg.base.description.as_deref().unwrap_or("");
        if !description.is_empty() {
            row.description = description.to_string();
        }
        row.keywords = pkg.base.keywords.clone();
    }
    let compatible = match project_unity {
        None => true,
        Some(unity) => compatible_with_unity(&pkg.base, unity),
    };
    let key = to_version_string(&pkg.base.version);
    if compatible {
        push_version(&mut row.unity_compatible, key, pkg.clone());
    } else {
        push_version(&mut row.unity_incompatible, key, pkg.clone());
    }
    match &pkg.source {
        TauriPackageSource::LocalUser => {
            push_unique(&mut row.sources, "User".to_string());
            if !hide_local_user_packages {
                push_unique(&mut row.visible_sources, "User".to_string());
            }
        }
        TauriPackageSource::Remote { id, display_name } => {
            push_unique(&mut row.sources, display_name.clone());
            if !hidden_repositories.contains(id.as_str()) {
                push_unique(&mut row.visible_sources, display_name.clone());
            }
        }
    }
}

/// The old UI's `isUnityCompatible`, including the VRChat SDK / resolver
/// Unity-version exceptions. Keep in sync with the rust logic.
pub(crate) fn compatible_with_unity(pkg: &TauriBasePackageInfo, unity_version: (u16, u8)) -> bool {
    let Some(pkg_unity) = pkg.unity else {
        return true;
    };
    let is_vrc_sdk = VRCSDK_PACKAGES.contains(&pkg.name.as_str());
    let is_resolver = pkg.name == "com.vrchat.core.vpm-resolver";
    if is_vrc_sdk {
        if pkg.version.major == 3 && pkg.version.minor <= 4 {
            return unity_version.0 == 2019;
        }
    } else if is_resolver
        && pkg.version.major == 0
        && pkg.version.minor == 1
        && pkg.version.patch <= 26
    {
        return unity_version.0 == 2019;
    }
    if is_vrc_sdk || is_resolver {
        // the package's own unity field must match the project's exactly
        return unity_version.0 == pkg_unity.0 && unity_version.1 == pkg_unity.1;
    }
    compare_unity_version(pkg_unity, unity_version) != Ordering::Greater
}

fn compare_unity_version(a: (u16, u8), b: (u16, u8)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
}

/// The newest stable (non-prerelease) version the row offers, or none;
/// `unityCompatible`/`unityIncompatible` are sorted newest first.
fn find_stable_latest(
    row: &PackageRowInfo,
    filter: &dyn Fn(&TauriPackage) -> bool,
) -> PackageLatestInfo {
    let Some((_, latest)) = row
        .unity_compatible
        .iter()
        .find(|(_, pkg)| pkg.base.version.pre.is_empty() && filter(pkg))
    else {
        return PackageLatestInfo::None;
    };
    let incompatible_latest = row
        .unity_incompatible
        .iter()
        .find(|(_, pkg)| pkg.base.version.pre.is_empty() && filter(pkg))
        .map(|(_, pkg)| pkg);
    PackageLatestInfo::Contains {
        pkg: latest.clone(),
        has_unity_incompatible_latest: incompatible_latest.is_some_and(|incompatible| {
            compare_version(&latest.base.version, &incompatible.base.version) == Ordering::Less
        }),
    }
}

/// The old `setUrlInfo`: the first URL wins, a newer source version
/// replaces it, and a `null` source (the installed package) always wins.
fn set_url_info(slot: &mut Option<UrlInfo>, url: Option<String>, version: Option<TauriVersion>) {
    let Some(url) = url else { return };
    match version {
        // the installed package's URL (null source) has the highest
        // priority and always wins
        None => *slot = Some(UrlInfo { url, source: None }),
        Some(version) => {
            let replace = match slot.as_ref() {
                // first URL takes it
                None => true,
                Some(current) => match &current.source {
                    // do not update an installed-package URL
                    None => false,
                    Some(current_source) => {
                        compare_version(current_source, &version) == Ordering::Less
                    }
                },
            };
            if replace {
                *slot = Some(UrlInfo {
                    url,
                    source: Some(version),
                });
            }
        }
    }
}

/// Adds `pkg` to a Unity bucket, replacing an existing entry with the
/// same version key (JS `Map.set`: last value wins, first position kept).
fn push_version(bucket: &mut Vec<(String, TauriPackage)>, key: String, pkg: TauriPackage) {
    match bucket.iter().position(|(existing, _)| *existing == key) {
        Some(position) => bucket[position].1 = pkg,
        None => bucket.push((key, pkg)),
    }
}

/// JS `Set.add`: unique values, first-insertion order.
fn push_unique(list: &mut Vec<String>, value: String) {
    if !list.contains(&value) {
        list.push(value);
    }
}

/// Flips a `Contains` latest info to `Upgradable` when the installed
/// version is older than the offered one (the old UI's per-field flip).
fn flip_to_upgradable(latest: &mut PackageLatestInfo, installed: &TauriVersion) {
    if matches!(latest, PackageLatestInfo::None) {
        return;
    }
    let latest_version = latest.pkg().expect("not None").base.version.clone();
    if compare_version(installed, &latest_version) == Ordering::Less {
        *latest = match std::mem::replace(latest, PackageLatestInfo::None) {
            PackageLatestInfo::Contains {
                pkg,
                has_unity_incompatible_latest,
            } => PackageLatestInfo::Upgradable {
                pkg,
                has_unity_incompatible_latest,
            },
            upgradable => upgradable,
        };
    }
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

    fn pre_version(major: u64, minor: u64, patch: u64, pre: &str) -> TauriVersion {
        TauriVersion {
            major,
            minor,
            patch,
            pre: pre.to_string(),
            build: String::new(),
        }
    }

    fn official(name: &str, version: TauriVersion) -> TauriPackage {
        TauriPackage {
            base: TauriBasePackageInfo {
                name: name.to_string(),
                display_name: Some(name.to_string()),
                description: Some(format!("desc of {name}")),
                keywords: vec![],
                version: version.clone(),
                unity: Some((2022, 3)),
                changelog_url: None,
                documentation_url: None,
                vpm_dependencies: vec![],
                legacy_packages: vec![],
                is_yanked: false,
            },
            source: TauriPackageSource::Remote {
                id: "official".to_string(),
                display_name: "VRChat Official".to_string(),
            },
        }
    }

    fn user_package(name: &str, version: TauriVersion) -> TauriPackage {
        TauriPackage {
            base: TauriBasePackageInfo {
                name: name.to_string(),
                display_name: None,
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
            source: TauriPackageSource::LocalUser,
        }
    }

    fn installed_entry(name: &str, version: TauriVersion) -> (String, TauriBasePackageInfo) {
        (
            name.to_string(),
            TauriBasePackageInfo {
                name: name.to_string(),
                display_name: Some(name.to_string()),
                description: Some(format!("desc of {name}")),
                keywords: vec![],
                version,
                unity: Some((2022, 3)),
                changelog_url: None,
                documentation_url: None,
                vpm_dependencies: vec![],
                legacy_packages: vec![],
                is_yanked: false,
            },
        )
    }

    fn project(installed: Vec<(String, TauriBasePackageInfo)>) -> TauriProjectDetails {
        TauriProjectDetails {
            unity: (2022, 3),
            unity_str: "2022.3.62f1".to_string(),
            unity_revision: None,
            installed_packages: installed,
            should_resolve: false,
            display_name: None,
        }
    }

    /// The installed-and-up-to-date row: the Installed column shows the
    /// version, the Latest column the same version, no upgrade button.
    #[test]
    fn installed_row_is_up_to_date() {
        let packages = vec![official("com.vrchat.base", version(3, 9, 0))];
        let details = project(vec![installed_entry("com.vrchat.base", version(3, 9, 0))]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, "com.vrchat.base");
        assert_eq!(row.display_name, "com.vrchat.base");
        let installed = row.installed.as_ref().expect("installed");
        assert_eq!(installed.version, version(3, 9, 0));
        assert!(!installed.yanked);
        assert!(matches!(row.latest, PackageLatestInfo::Contains { .. }));
        assert_eq!(
            to_version_string(&row.latest.pkg().unwrap().base.version),
            "3.9.0"
        );
        assert_eq!(row.sources, vec!["VRChat Official".to_string()]);
        assert_eq!(row.visible_sources, row.sources);
    }

    /// An installed package older than the newest compatible version: the
    /// latest info flips to upgradable (the Latest column's upgrade button).
    #[test]
    fn updatable_row_flips_latest_to_upgradable() {
        let packages = vec![
            official("com.example.pkg", version(1, 0, 0)),
            official("com.example.pkg", version(1, 1, 0)),
        ];
        let details = project(vec![installed_entry("com.example.pkg", version(1, 0, 0))]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let row = &rows[0];
        assert!(matches!(row.latest, PackageLatestInfo::Upgradable { .. }));
        assert_eq!(
            to_version_string(&row.latest.pkg().unwrap().base.version),
            "1.1.0"
        );
        assert!(matches!(
            row.stable_latest,
            PackageLatestInfo::Upgradable { .. }
        ));
        assert_eq!(row.installed.as_ref().unwrap().version, version(1, 0, 0));
    }

    /// A repository package the project does not have: not installed, the
    /// row's name renders dimmed and the Latest column the version.
    #[test]
    fn missing_row_is_not_installed() {
        let packages = vec![official("com.example.pkg", version(1, 0, 0))];
        let rows = combine_packages_and_project_details(&packages, None, &[], false, &[], false);
        let row = &rows[0];
        assert!(row.installed.is_none());
        assert!(matches!(row.latest, PackageLatestInfo::Contains { .. }));
    }

    /// The installed version yanked in the repository: the row flags the
    /// installed version yanked and, having no other compatible version,
    /// the latest info is none.
    #[test]
    fn yanked_installed_version_is_flagged() {
        let mut yanked = official("com.example.pkg", version(1, 0, 0));
        yanked.base.is_yanked = true;
        let packages = vec![yanked];
        let details = project(vec![installed_entry("com.example.pkg", version(1, 0, 0))]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let row = &rows[0];
        assert!(row.installed.as_ref().unwrap().yanked);
        assert!(matches!(row.latest, PackageLatestInfo::None));
    }

    /// Installed rows sort before the rest; the rest keeps insertion order.
    #[test]
    fn installed_rows_sort_first() {
        let packages = vec![
            official("com.a.uninstalled", version(1, 0, 0)),
            official("com.b.installed", version(1, 0, 0)),
            official("com.c.uninstalled", version(1, 0, 0)),
        ];
        let details = project(vec![installed_entry("com.b.installed", version(1, 0, 0))]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["com.b.installed", "com.a.uninstalled", "com.c.uninstalled"]
        );
    }

    /// Versions the project's Unity cannot run land in the incompatible
    /// bucket and never become the latest.
    #[test]
    fn unity_incompatible_versions_are_split_out() {
        let mut newer = official("com.example.pkg", version(1, 1, 0));
        newer.base.unity = Some((2023, 1));
        let packages = vec![official("com.example.pkg", version(1, 0, 0)), newer];
        let rows = combine_packages_and_project_details(
            &packages,
            Some(&project(vec![])),
            &[],
            false,
            &[],
            false,
        );
        let row = &rows[0];
        assert_eq!(row.unity_compatible.len(), 1);
        assert_eq!(row.unity_incompatible.len(), 1);
        assert_eq!(
            to_version_string(&row.latest.pkg().unwrap().base.version),
            "1.0.0"
        );
    }

    /// The VRChat SDK / resolver Unity-version exceptions: old SDK majors
    /// pin to Unity 2019, and once the SDK pins apply the package's own
    /// unity field must match the project's exactly.
    #[test]
    fn vrc_sdk_unity_exceptions() {
        let mut sdk = official("com.vrchat.base", version(3, 4, 0));
        sdk.base.unity = Some((2022, 3));
        let project_2019 = TauriProjectDetails {
            unity: (2019, 4),
            ..project(vec![])
        };
        let rows_2019 = combine_packages_and_project_details(
            &[sdk.clone()],
            Some(&project_2019),
            &[],
            false,
            &[],
            false,
        );
        assert_eq!(rows_2019[0].unity_compatible.len(), 1);
        let rows_2022 = combine_packages_and_project_details(
            &[sdk],
            Some(&project(vec![])),
            &[],
            false,
            &[],
            false,
        );
        assert_eq!(rows_2022[0].unity_compatible.len(), 0);
        assert_eq!(rows_2022[0].unity_incompatible.len(), 1);
    }

    /// Hidden repositories contribute the source name but never versions:
    /// the row's source list stays empty of them and the row is hidden.
    #[test]
    fn hidden_repositories_contribute_sources_only() {
        let packages = vec![official("com.example.pkg", version(1, 0, 0))];
        let rows = combine_packages_and_project_details(
            &packages,
            None,
            &["official".to_string()],
            false,
            &[],
            false,
        );
        let row = &rows[0];
        assert_eq!(row.sources, vec!["VRChat Official".to_string()]);
        assert!(row.visible_sources.is_empty());
        assert!(row.is_there_source);
        assert!(row.is_hidden());
    }

    /// Local user packages hide with the `hide_local_user_packages`
    /// setting but still create their row's source entry.
    #[test]
    fn hidden_user_packages_still_have_sources() {
        let packages = vec![user_package("com.example.local", version(1, 0, 0))];
        let rows = combine_packages_and_project_details(&packages, None, &[], true, &[], false);
        let row = &rows[0];
        assert_eq!(row.sources, vec!["User".to_string()]);
        assert!(row.visible_sources.is_empty());
        assert!(row.is_hidden());
    }

    /// Installing one SDK removes the other SDK's rows and every package
    /// that depends on them, recursively (the old UI's avatars/worlds
    /// exclusion).
    #[test]
    fn sdk_mismatch_removes_the_other_sdk_and_dependants() {
        let mut depends = official("com.example.depends", version(1, 0, 0));
        depends.base.vpm_dependencies = vec!["com.vrchat.worlds".to_string()];
        let packages = vec![
            official("com.vrchat.avatars", version(3, 9, 0)),
            official("com.vrchat.worlds", version(3, 9, 0)),
            depends,
        ];
        let details = project(vec![installed_entry(
            "com.vrchat.avatars",
            version(3, 9, 0),
        )]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["com.vrchat.avatars"]);
    }

    /// Legacy packages of installed packages are dropped from the list.
    #[test]
    fn legacy_packages_are_removed() {
        let mut entry = installed_entry("com.example.new", version(1, 0, 0));
        entry.1.legacy_packages = vec!["com.example.legacy".to_string()];
        let packages = vec![
            official("com.example.new", version(1, 0, 0)),
            official("com.example.legacy", version(1, 0, 0)),
        ];
        let details = project(vec![entry]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["com.example.new"]);
    }

    /// Prerelease versions stay out of the cache fold unless the setting
    /// shows them.
    #[test]
    fn prereleases_need_the_setting() {
        let packages = vec![
            official("com.example.pkg", version(1, 0, 0)),
            official("com.example.pkg", pre_version(1, 1, 0, "beta.1")),
        ];
        let hidden = combine_packages_and_project_details(&packages, None, &[], false, &[], false);
        assert_eq!(hidden[0].unity_compatible.len(), 1);
        let shown = combine_packages_and_project_details(&packages, None, &[], false, &[], true);
        assert_eq!(shown[0].unity_compatible.len(), 2);
        assert_eq!(
            to_version_string(&shown[0].latest.pkg().unwrap().base.version),
            "1.1.0-beta.1"
        );
    }

    /// The display fields come from the newest known version; the
    /// installed package's display name and keywords override once
    /// installed.
    #[test]
    fn display_fields_follow_the_newest_version() {
        let mut old = official("com.example.pkg", version(1, 0, 0));
        old.base.display_name = Some("Old Name".to_string());
        let mut new = official("com.example.pkg", version(1, 1, 0));
        new.base.display_name = Some("New Name".to_string());
        new.base.keywords = vec!["new-key".to_string()];
        let packages = vec![old, new];
        let rows = combine_packages_and_project_details(&packages, None, &[], false, &[], false);
        assert_eq!(rows[0].display_name, "New Name");
        assert_eq!(rows[0].info_source, version(1, 1, 0));
        assert_eq!(rows[0].keywords, vec!["new-key".to_string()]);

        let mut installed = installed_entry("com.example.pkg", version(1, 0, 0));
        installed.1.display_name = Some("Installed Name".to_string());
        installed.1.keywords = vec!["installed-key".to_string()];
        let details = project(vec![installed]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        assert_eq!(rows[0].display_name, "Installed Name");
        assert_eq!(
            rows[0].keywords,
            vec!["installed-key".to_string(), "new-key".to_string()]
        );
    }

    /// The installed package's changelog link outranks repository ones
    /// (the null-source fast path of the old `setUrlInfo`).
    #[test]
    fn installed_url_wins_over_repository_urls() {
        let mut repo = official("com.example.pkg", version(1, 0, 0));
        repo.base.changelog_url = Some("https://repo.example/changelog".to_string());
        let packages = vec![repo];
        let mut entry = installed_entry("com.example.pkg", version(1, 0, 0));
        entry.1.changelog_url = Some("https://installed.example/changelog".to_string());
        let details = project(vec![entry]);
        let rows =
            combine_packages_and_project_details(&packages, Some(&details), &[], false, &[], false);
        let info = rows[0].changelog_url.as_ref().expect("changelog");
        assert_eq!(info.url, "https://installed.example/changelog");
        assert!(info.source.is_none());
    }

    /// `compareVersion` prerelease rules: an empty prerelease outranks any
    /// non-empty one, numeric identifiers compare by value, and a shorter
    /// identifier list is smaller.
    #[test]
    fn version_comparison_follows_the_old_ui() {
        assert_eq!(
            compare_version(&version(1, 0, 0), &pre_version(1, 0, 0, "beta")),
            Ordering::Greater
        );
        assert_eq!(
            compare_version(&pre_version(1, 0, 0, "beta"), &version(1, 0, 0)),
            Ordering::Less
        );
        assert_eq!(
            compare_version(&pre_version(1, 0, 0, "1"), &pre_version(1, 0, 0, "2")),
            Ordering::Less
        );
        assert_eq!(
            compare_version(
                &pre_version(1, 0, 0, "alpha"),
                &pre_version(1, 0, 0, "beta")
            ),
            Ordering::Less
        );
        assert_eq!(
            compare_version(
                &pre_version(1, 0, 0, "alpha"),
                &pre_version(1, 0, 0, "alpha.1")
            ),
            Ordering::Less
        );
        assert_eq!(
            compare_version(&pre_version(1, 0, 0, "10"), &pre_version(1, 0, 0, "9")),
            Ordering::Greater
        );
        assert_eq!(
            compare_version(&version(2, 0, 0), &version(1, 9, 9)),
            Ordering::Greater
        );
    }

    /// `toVersionString` renders pre/build suffixes.
    #[test]
    fn version_string_format() {
        assert_eq!(to_version_string(&version(1, 2, 3)), "1.2.3");
        assert_eq!(
            to_version_string(&pre_version(1, 2, 3, "beta.1")),
            "1.2.3-beta.1"
        );
        let mut with_build = version(1, 2, 3);
        with_build.build = "sha.1".to_string();
        assert_eq!(to_version_string(&with_build), "1.2.3+sha.1");
    }
}
