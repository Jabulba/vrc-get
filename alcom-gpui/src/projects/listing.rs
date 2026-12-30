/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects-list screen's data behavior, ported from the old UI:
//!
//! - display info (type kind / legacy flag / display labels) —
//!   `app/_main/projects/-project-row.tsx` `getProjectDisplayInfo`,
//!   `ProjectDisplayType`, `LegacyProjectTypes`;
//! - the sort/search pipeline — `-projects-list-card.tsx` `sortSearchProjects`,
//!   `compareProjectType`; the Unity comparison — `lib/version.ts`
//!   `compareUnityVersionString`;
//! - date formatting — `lib/dateToString.ts` `dayToString`, `dateToString`,
//!   `formatDateOffset`;
//! - the sorting / view-mode / mismatch state machines — `index.tsx`,
//!   `-projects-list-card.tsx`, `-projects-grid-card.tsx`,
//!   `-project-list-mismatch.tsx`.
//!
//! The contracts below are committed first (ticket #012 TDD): they encode the
//! old UI's observed behavior (including its committed parity artifacts, whose
//! frozen clock is 2026-06-15T12:00:00Z) and drive the implementation green.

use std::cmp::Ordering;

use alcom_core::operations::projects::{TauriProject, TauriProjectType};
use vrc_get_vpm::version::{ReleaseType, UnityVersion};

/// What a project row shows about its type — the old UI's
/// `ProjectDisplayType` (`-project-row.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTypeKind {
    Avatars,
    Worlds,
    Sdk2,
    Unknown,
}

/// Maps a project type onto the row's display kind.
///
/// Port of `getProjectDisplayInfo`'s type mapping in `-project-row.tsx`.
pub fn project_type_kind(project_type: &TauriProjectType) -> ProjectTypeKind {
    match project_type {
        TauriProjectType::Avatars
        | TauriProjectType::LegacyAvatars
        | TauriProjectType::UpmAvatars => ProjectTypeKind::Avatars,
        TauriProjectType::Worlds | TauriProjectType::LegacyWorlds | TauriProjectType::UpmWorlds => {
            ProjectTypeKind::Worlds
        }
        TauriProjectType::LegacySdk2 => ProjectTypeKind::Sdk2,
        TauriProjectType::Unknown | TauriProjectType::UpmStarter | TauriProjectType::VpmStarter => {
            ProjectTypeKind::Unknown
        }
    }
}

/// Whether the row shows the destructive "Legacy" marker — the old UI's
/// `LegacyProjectTypes` set in `-project-row.tsx`.
pub fn is_legacy_type(project_type: &TauriProjectType) -> bool {
    matches!(
        project_type,
        TauriProjectType::LegacySdk2
            | TauriProjectType::LegacyWorlds
            | TauriProjectType::LegacyAvatars
            | TauriProjectType::UpmWorlds
            | TauriProjectType::UpmAvatars
            | TauriProjectType::UpmStarter
    )
}

/// The package action for a project, shared by the library views and menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PackageAction {
    Manage,
    Migrate,
    Sdk2,
    Upm,
    UnityTooOld,
}

impl PackageAction {
    pub fn for_project(project: &TauriProject) -> Self {
        if compare_unity_version_string(project.unity(), "2018.0.0f0").is_lt() {
            return Self::UnityTooOld;
        }
        match project.project_type() {
            TauriProjectType::LegacySdk2 => Self::Sdk2,
            TauriProjectType::LegacyWorlds | TauriProjectType::LegacyAvatars => Self::Migrate,
            TauriProjectType::UpmWorlds
            | TauriProjectType::UpmAvatars
            | TauriProjectType::UpmStarter => Self::Upm,
            _ => Self::Manage,
        }
    }

    pub fn migration(self) -> bool {
        matches!(self, Self::Migrate | Self::Sdk2)
    }

    pub fn enabled(self) -> bool {
        matches!(self, Self::Manage | Self::Migrate)
    }
}

/// The i18n key of the type label for a display kind: `projects:type:{kind}`.
pub fn display_type_key(kind: ProjectTypeKind) -> &'static str {
    match kind {
        ProjectTypeKind::Avatars => "projects:type:avatars",
        ProjectTypeKind::Worlds => "projects:type:worlds",
        ProjectTypeKind::Sdk2 => "projects:type:sdk2",
        ProjectTypeKind::Unknown => "projects:type:unknown",
    }
}

/// Orders two project types the way `compareProjectType` in
/// `-projects-list-card.tsx` does, ascending.
///
/// The old UI's chain of early returns yields this total order:
/// Avatars < Worlds < VpmStarter < Unknown < UpmAvatars < LegacyAvatars <
/// UpmWorlds < LegacyWorlds < UpmStarter < LegacySdk2.
pub fn compare_project_type(a: &TauriProjectType, b: &TauriProjectType) -> Ordering {
    fn rank(project_type: &TauriProjectType) -> u8 {
        match project_type {
            TauriProjectType::Avatars => 0,
            TauriProjectType::Worlds => 1,
            TauriProjectType::VpmStarter => 2,
            TauriProjectType::Unknown => 3,
            TauriProjectType::UpmAvatars => 4,
            TauriProjectType::LegacyAvatars => 5,
            TauriProjectType::UpmWorlds => 6,
            TauriProjectType::LegacyWorlds => 7,
            TauriProjectType::UpmStarter => 8,
            TauriProjectType::LegacySdk2 => 9,
        }
    }
    rank(a).cmp(&rank(b))
}

/// Parses a Unity version string the way `parseUnityVersion` in
/// `vrc-get-gui/lib/version.ts` does: `major.minor.patch[type]increment` with
/// an optional china increment, or the bare `major.minor.patch` (channel
/// `f`, increment 1). Anything else — including strings with suffixes the
/// TypeScript grammar rejects — is unparseable.
fn parse_unity_version_ts(input: &str) -> Option<UnityVersion> {
    fn all_digits(part: &str) -> bool {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
    }

    let mut parts = input.split('.');
    let (Some(major), Some(minor), Some(patch_and_tail)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if parts.next().is_some() {
        // The TypeScript grammar allows at most three dot-separated parts.
        return None;
    }
    if !all_digits(major) || !all_digits(minor) {
        return None;
    }
    if all_digits(patch_and_tail) {
        // The bare `major.minor.revision` form.
        return UnityVersion::parse_no_type_increment(input);
    }
    // `revision[type]increment[c<china>]` in one dot-separated part.
    let digits_end = patch_and_tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(patch_and_tail.len());
    if digits_end == 0 || digits_end == patch_and_tail.len() {
        return None;
    }
    if !matches!(
        patch_and_tail.as_bytes()[digits_end],
        b'a' | b'b' | b'f' | b'c' | b'p' | b'x'
    ) {
        return None;
    }
    let rest = &patch_and_tail[digits_end + 1..];
    match rest.split_once('c') {
        Some((increment, china)) if all_digits(increment) && all_digits(china) => {
            UnityVersion::parse(input)
        }
        None if all_digits(rest) => UnityVersion::parse(input),
        _ => None,
    }
}

/// The channel rank of `compareUnityChannel` in `vrc-get-gui/lib/version.ts`:
/// `a < b < f (= c) < p < x`.
fn unity_channel_rank(release_type: ReleaseType) -> u8 {
    match release_type {
        ReleaseType::Alpha => 0,
        ReleaseType::Beta => 1,
        ReleaseType::Normal | ReleaseType::China => 2,
        ReleaseType::Patch => 3,
        ReleaseType::Experimental => 4,
    }
}

/// Compares two Unity version strings the way `compareUnityVersionString` in
/// `vrc-get-gui/lib/version.ts` does: unparseable versions sort after every
/// parseable one, two unparseable versions compare as text, and the china
/// increment is ignored.
pub fn compare_unity_version_string(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (a_parsed, b_parsed) = (parse_unity_version_ts(a), parse_unity_version_ts(b));
    match (a_parsed, b_parsed) {
        (None, None) => locale_cmp(a, b),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x
            .major()
            .cmp(&y.major())
            .then_with(|| x.minor().cmp(&y.minor()))
            .then_with(|| x.revision().cmp(&y.revision()))
            .then_with(|| unity_channel_rank(x.type_()).cmp(&unity_channel_rank(y.type_())))
            .then_with(|| x.increment().cmp(&y.increment())),
    }
}

/// Returns the release-stream name of a Unity version the way
/// `unityMajorName` in `vrc-get-gui/lib/version.ts` does: `"2022"` for
/// 2022.3.22f1 and `"6.0"` for 6000.0.58f2 (since Unity 6 the minor version
/// is a separate release stream). Unparseable versions come back verbatim.
pub fn unity_major_name(version: &str) -> String {
    match parse_unity_version_ts(version) {
        None => version.to_string(),
        Some(parsed) if parsed.major() >= 6000 => {
            if parsed.major() % 1000 == 0 {
                format!("{}.{}", parsed.major() / 1000, parsed.minor())
            } else {
                format!("{}.{}", parsed.major(), parsed.minor())
            }
        }
        Some(parsed) => format!("{}", parsed.major()),
    }
}

/// Whether a Unity version string is a China variant
/// (`parseUnityVersion(s)?.chinaIncrement != null`).
pub fn is_china_unity_version(version: &str) -> bool {
    parse_unity_version_ts(version)
        .and_then(|parsed| parsed.china_increment())
        .is_some()
}

/// The major version number of a Unity version string as parsed by
/// [`parse_unity_version_ts`] (the old `parseUnityVersion(v)?.major`).
pub fn parse_unity_version_major(version: &str) -> Option<u16> {
    parse_unity_version_ts(version).map(|parsed| parsed.major())
}

const MS_PER_DAY: i64 = 86_400_000;

/// The civil date (year, month, day) of `days` days after the Unix epoch in
/// UTC — Howard Hinnant's `civil_from_days` algorithm.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Splits epoch milliseconds into UTC day and second-of-day components.
fn utc_components(millis: i64) -> (i64, i64, i64, i64) {
    let days = millis.div_euclid(MS_PER_DAY);
    let second_of_day = millis.rem_euclid(MS_PER_DAY) / 1000;
    let (year, month, day) = civil_from_days(days);
    (year, month, day, second_of_day)
}

/// Formats epoch milliseconds as `YYYY-MM-DD` — `dayToString` in
/// `vrc-get-gui/lib/dateToString.ts`.
///
/// The old UI formats in the host's local zone; the committed parity
/// artifacts were captured in UTC, so this formats in UTC. (Residual: a
/// local-zone port needs a timezone database the dependency tree lacks.)
pub fn day_string(millis: i64) -> String {
    let (year, month, day, _) = utc_components(millis);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Formats epoch milliseconds as `YYYY-MM-DD HH:MM:SS` — `dateToString` in
/// `vrc-get-gui/lib/dateToString.ts`, UTC like [`day_string`].
pub fn date_string(millis: i64) -> String {
    let (year, month, day, second_of_day) = utc_components(millis);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        second_of_day / 3600,
        (second_of_day / 60) % 60,
        second_of_day % 60
    )
}

/// Formats a last-modified timestamp as a `(i18n key, count)` pair —
/// `formatDateOffset` in `vrc-get-gui/lib/dateToString.ts`. The count is
/// `Math.floor` of the signed diff, so future dates count negatively, and
/// the `moments` bucket always counts 0.
pub fn format_date_offset(last_modified: i64, now: i64) -> (&'static str, i64) {
    const PER_MINUTE: i64 = 60_000;
    const PER_HOUR: i64 = 60 * PER_MINUTE;
    const PER_DAY: i64 = 24 * PER_HOUR;
    const PER_WEEK: i64 = 7 * PER_DAY;
    const PER_MONTH: i64 = 30 * PER_DAY;
    const PER_YEAR: i64 = 365 * PER_DAY;

    let diff = now - last_modified;
    let diff_abs = diff.abs();
    if diff_abs < PER_MINUTE {
        return ("general:last modified:moments", 0);
    }
    let count = |per: i64| (diff as f64 / per as f64).floor() as i64;
    if diff_abs < PER_HOUR {
        return ("general:last modified:minutes", count(PER_MINUTE));
    }
    if diff_abs < PER_DAY {
        return ("general:last modified:hours", count(PER_HOUR));
    }
    if diff_abs < PER_WEEK {
        return ("general:last modified:days", count(PER_DAY));
    }
    if diff_abs < PER_MONTH {
        return ("general:last modified:weeks", count(PER_WEEK));
    }
    if diff_abs < PER_YEAR {
        return ("general:last modified:months", count(PER_MONTH));
    }
    ("general:last modified:years", count(PER_YEAR))
}

/// Whether a project matches the search needle — the old UI filters on
/// `name` or `display_name`, case-insensitively (`sortSearchProjects` in
/// `-projects-list-card.tsx`).
pub fn matches_search(project: &TauriProject, search: &str) -> bool {
    let needle = search.to_lowercase();
    project.name().to_lowercase().contains(&needle)
        || project
            .display_name()
            .unwrap_or("")
            .to_lowercase()
            .contains(&needle)
}

/// The sortable columns of the list header — the old UI's `ProjectSorting`
/// base keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortingKey {
    CreatedAt,
    LastModified,
    Name,
    Type,
    Unity,
}

impl SortingKey {
    fn from_config(value: &str) -> Option<Self> {
        match value {
            "createdAt" => Some(Self::CreatedAt),
            "lastModified" => Some(Self::LastModified),
            "name" => Some(Self::Name),
            "type" => Some(Self::Type),
            "unity" => Some(Self::Unity),
            _ => None,
        }
    }

    pub fn as_config(self) -> &'static str {
        match self {
            Self::CreatedAt => "createdAt",
            Self::LastModified => "lastModified",
            Self::Name => "name",
            Self::Type => "type",
            Self::Unity => "unity",
        }
    }
}

/// The persisted sorting choice: a key plus the reversed flag the config
/// string carries as a `Reversed` suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sorting {
    key: SortingKey,
    reversed: bool,
}

impl Sorting {
    pub fn new(key: SortingKey, reversed: bool) -> Self {
        Self { key, reversed }
    }

    pub fn key(self) -> SortingKey {
        self.key
    }

    pub fn reversed(self) -> bool {
        self.reversed
    }

    /// The config string this sorting choice persists as.
    pub fn as_config(self) -> String {
        if self.reversed {
            format!("{}Reversed", self.key.as_config())
        } else {
            self.key.as_config().to_string()
        }
    }
}

/// Whether a config string is a sorting value — `isSorting` in
/// `-projects-list-card.tsx`.
pub fn is_sorting(value: &str) -> bool {
    match value.strip_suffix("Reversed") {
        Some(base) => SortingKey::from_config(base).is_some(),
        None => SortingKey::from_config(value).is_some(),
    }
}

/// Parses a config sorting string; an unknown value falls back to
/// `lastModified`, the old UI's default.
pub fn parse_sorting(value: &str) -> Sorting {
    let (base, reversed) = match value.strip_suffix("Reversed") {
        Some(base) => (base, true),
        None => (value, false),
    };
    Sorting::new(
        SortingKey::from_config(base).unwrap_or(SortingKey::LastModified),
        reversed,
    )
}

/// The header-click sorting transition — `setSorting` in
/// `-projects-list-card.tsx`: clicking the current column reverses it;
/// clicking a reversed column or another column selects it ascending.
pub fn toggle_sorting(current: Sorting, clicked_key: SortingKey) -> Sorting {
    if current.key() == clicked_key {
        Sorting::new(clicked_key, !current.reversed())
    } else {
        Sorting::new(clicked_key, false)
    }
}

/// The grid select's key change keeps the current direction flag —
/// `-projects-grid-card.tsx`.
pub fn grid_sorting_key_change(current: Sorting, new_key: SortingKey) -> Sorting {
    Sorting::new(new_key, current.reversed())
}

/// The grid's arrow button flips the direction flag —
/// `-projects-grid-card.tsx`.
pub fn grid_toggle_order(current: Sorting) -> Sorting {
    Sorting::new(current.key(), !current.reversed())
}

/// The view mode — the config's `project_view_mode` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    List,
    Grid,
}

impl ViewMode {
    /// An unknown config value means `List`, the old UI's default.
    pub fn from_config(value: &str) -> Self {
        if value == "Grid" {
            Self::Grid
        } else {
            Self::List
        }
    }

    pub fn as_config(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Grid => "Grid",
        }
    }

    /// The toggle — `index.tsx`: `List` becomes `Grid`, anything else
    /// becomes `List`.
    pub fn toggle(self) -> Self {
        match self {
            Self::List => Self::Grid,
            Self::Grid => Self::List,
        }
    }
}

/// The mismatch dialog's open state after a data load — `index.tsx`: the
/// dialog opens while undecided (`None`) and the load found projects that
/// exist on only one side; once decided the state is kept. `None` out means
/// "no decision to make".
pub fn mismatch_dialog_next(
    only_in_vcc: usize,
    only_in_vrc_get: usize,
    open: Option<bool>,
) -> Option<bool> {
    if open.is_none() && (only_in_vcc > 0 || only_in_vrc_get > 0) {
        Some(true)
    } else {
        open
    }
}

/// Approximates `String.prototype.localeCompare` for the ASCII project names
/// and display names the old UI sorts: case-insensitive first, lowercase
/// before uppercase on ties, then code point order.
fn locale_cmp(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars();
    let mut b_chars = b.chars();
    loop {
        match (a_chars.next(), b_chars.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ac), Some(bc)) => {
                let al = ac.to_lowercase().next().unwrap_or(ac);
                let bl = bc.to_lowercase().next().unwrap_or(bc);
                match al.cmp(&bl) {
                    Ordering::Equal => match (ac.is_lowercase(), bc.is_lowercase()) {
                        (true, false) => return Ordering::Less,
                        (false, true) => return Ordering::Greater,
                        _ => {
                            let ordering = ac.cmp(&bc);
                            if ordering != Ordering::Equal {
                                return ordering;
                            }
                        }
                    },
                    ordering => return ordering,
                }
            }
        }
    }
}

/// The display name a row sorts under: the display name when set, the
/// directory name otherwise — `sortSearchProjects` in
/// `-projects-list-card.tsx`.
fn sort_name(project: &TauriProject) -> &str {
    project.display_name().unwrap_or(project.name())
}

/// Filters and orders projects the way `sortSearchProjects` in
/// `-projects-list-card.tsx` does: the search filter runs first, then a
/// last-modified-descending pass, then the selected sort — every sorting
/// string has its own directional comparator (`createdAt`/`lastModified`
/// base descending, `name`/`type`/`unity` base ascending, the `Reversed`
/// variants flip) — and favorites float to the top.
pub fn sort_search_projects<'a>(
    projects: &'a [TauriProject],
    search: &str,
    sorting: Sorting,
) -> Vec<&'a TauriProject> {
    let mut result: Vec<&TauriProject> = projects
        .iter()
        .filter(|project| matches_search(project, search))
        .collect();

    // The old UI's first pass: last modified descending.
    result.sort_by_key(|project| std::cmp::Reverse((*project).last_modified()));

    // Then the selected key's own sort. The old UI gives every sorting
    // string — including the `Reversed` variants — its own comparator:
    // `createdAt`/`lastModified` descend by default, `name`/`type`/`unity`
    // ascend, and the reversed variant flips the direction.
    let base_ascending = |a: &&TauriProject, b: &&TauriProject| match sorting.key() {
        SortingKey::CreatedAt => a.created_at().cmp(&b.created_at()),
        SortingKey::LastModified => a.last_modified().cmp(&b.last_modified()),
        SortingKey::Name => locale_cmp(sort_name(a), sort_name(b)),
        SortingKey::Type => compare_project_type(&a.project_type(), &b.project_type()),
        SortingKey::Unity => compare_unity_version_string(a.unity(), b.unity()),
    };
    let descending = matches!(
        sorting.key(),
        SortingKey::CreatedAt | SortingKey::LastModified
    ) != sorting.reversed();
    if descending {
        result.sort_by(|a, b| base_ascending(b, a));
    } else {
        result.sort_by(base_ascending);
    }

    // Favorites first, stable within their group.
    result.sort_by_key(|project| std::cmp::Reverse((*project).favorite()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcom_core::operations::projects::{TauriProject, TauriProjectType};
    use serde_json::json;

    /// The frozen clock every committed old-UI parity artifact was captured
    /// with (`vrc-get-gui/harness/fixtures/base.json` `clock.fixedNow`).
    const NOW_MS: i64 = 1_781_524_800_000; // 2026-06-15T12:00:00Z

    fn ptype(value: &str) -> TauriProjectType {
        serde_json::from_str(&format!("\"{value}\""))
            .expect("the test project type must deserialize")
    }

    fn project(value: serde_json::Value) -> TauriProject {
        serde_json::from_value(value).expect("the test project payload must deserialize")
    }

    /// The `base.json` fixture payload: the projects every populated parity
    /// scenario renders.
    fn fixture_projects() -> Vec<TauriProject> {
        vec![
            project(json!({
                "name": "AvatarWorld",
                "path": "/home/tester/Projects/AvatarWorld",
                "project_type": "Avatars",
                "unity": "2022.3.62f1",
                "unity_revision": "a3f0e8e",
                "last_modified": 1_781_481_600_000i64,
                "created_at": 1_749_043_200_000i64,
                "display_name": null,
                "favorite": false,
                "is_exists": true,
                "is_valid": true,
            })),
            project(json!({
                "name": "MyWorld",
                "path": "/home/tester/Projects/MyWorld",
                "project_type": "Worlds",
                "unity": "2022.3.62f1",
                "unity_revision": null,
                "last_modified": 1_781_308_800_000i64,
                "created_at": 1_746_364_800_000i64,
                "display_name": "My Cool World",
                "favorite": false,
                "is_exists": true,
                "is_valid": true,
            })),
            project(json!({
                "name": "SDK2World",
                "path": "/home/tester/Projects/SDK2World",
                "project_type": "LegacySdk2",
                "unity": "2019.4.31f1",
                "unity_revision": null,
                "last_modified": 1_743_523_200_000i64,
                "created_at": 1_600_000_000_000i64,
                "display_name": null,
                "favorite": false,
                "is_exists": true,
                "is_valid": true,
            })),
        ]
    }

    #[test]
    fn only_legacy_sdk3_projects_with_upm_support_can_migrate() {
        use PackageAction::*;
        let mut seed = serde_json::to_value(&fixture_projects()[0]).unwrap();
        for (kind, expected) in [
            ("LegacyWorlds", Migrate),
            ("LegacyAvatars", Migrate),
            ("LegacySdk2", Sdk2),
            ("UpmWorlds", Upm),
            ("UpmAvatars", Upm),
            ("UpmStarter", Upm),
            ("Worlds", Manage),
            ("Avatars", Manage),
            ("VpmStarter", Manage),
            ("Unknown", Manage),
        ] {
            seed["project_type"] = json!(kind);
            seed["unity"] = json!("2019.4.31f1");
            let action = PackageAction::for_project(&project(seed.clone()));
            assert_eq!(action, expected);
            assert_eq!(action.enabled(), matches!(expected, Manage | Migrate));
            seed["unity"] = json!("2017.4.40f1");
            assert_eq!(
                PackageAction::for_project(&project(seed.clone())),
                UnityTooOld
            );
        }
    }

    #[test]
    fn project_type_kind_and_legacy_flag_mirror_the_old_ui() {
        // ProjectDisplayType + LegacyProjectTypes in -project-row.tsx.
        assert_eq!(
            project_type_kind(&ptype("Avatars")),
            ProjectTypeKind::Avatars
        );
        assert_eq!(
            project_type_kind(&ptype("LegacyAvatars")),
            ProjectTypeKind::Avatars
        );
        assert_eq!(
            project_type_kind(&ptype("UpmAvatars")),
            ProjectTypeKind::Avatars
        );
        assert_eq!(project_type_kind(&ptype("Worlds")), ProjectTypeKind::Worlds);
        assert_eq!(
            project_type_kind(&ptype("LegacyWorlds")),
            ProjectTypeKind::Worlds
        );
        assert_eq!(
            project_type_kind(&ptype("UpmWorlds")),
            ProjectTypeKind::Worlds
        );
        assert_eq!(
            project_type_kind(&ptype("LegacySdk2")),
            ProjectTypeKind::Sdk2
        );
        assert_eq!(
            project_type_kind(&ptype("Unknown")),
            ProjectTypeKind::Unknown
        );
        assert_eq!(
            project_type_kind(&ptype("UpmStarter")),
            ProjectTypeKind::Unknown
        );
        assert_eq!(
            project_type_kind(&ptype("VpmStarter")),
            ProjectTypeKind::Unknown
        );

        assert!(!is_legacy_type(&ptype("Avatars")));
        assert!(!is_legacy_type(&ptype("Worlds")));
        assert!(is_legacy_type(&ptype("LegacySdk2")));
        assert!(is_legacy_type(&ptype("LegacyWorlds")));
        assert!(is_legacy_type(&ptype("LegacyAvatars")));
        assert!(is_legacy_type(&ptype("UpmWorlds")));
        assert!(is_legacy_type(&ptype("UpmAvatars")));
        assert!(is_legacy_type(&ptype("UpmStarter")));
        assert!(!is_legacy_type(&ptype("Unknown")));
        assert!(!is_legacy_type(&ptype("VpmStarter")));

        // The row label key per kind: `projects:type:{kind}`.
        assert_eq!(
            display_type_key(ProjectTypeKind::Avatars),
            "projects:type:avatars"
        );
        assert_eq!(
            display_type_key(ProjectTypeKind::Worlds),
            "projects:type:worlds"
        );
        assert_eq!(
            display_type_key(ProjectTypeKind::Sdk2),
            "projects:type:sdk2"
        );
        assert_eq!(
            display_type_key(ProjectTypeKind::Unknown),
            "projects:type:unknown"
        );
    }

    #[test]
    fn compare_project_type_orders_like_the_old_ui_chain() {
        use std::cmp::Ordering;
        // compareProjectType's ascending chain: avatars first, legacy sdk2
        // last, the legacy/UPM pairs and unknown families in between.
        let ascending = [
            "Avatars",
            "Worlds",
            "VpmStarter",
            "Unknown",
            "UpmAvatars",
            "LegacyAvatars",
            "UpmWorlds",
            "LegacyWorlds",
            "UpmStarter",
            "LegacySdk2",
        ];
        for pair in ascending.windows(2) {
            let (a, b) = (ptype(pair[0]), ptype(pair[1]));
            assert_eq!(
                compare_project_type(&a, &b),
                Ordering::Less,
                "{} must sort before {}",
                pair[0],
                pair[1]
            );
            assert_eq!(
                compare_project_type(&b, &a),
                Ordering::Greater,
                "{} must sort after {}",
                pair[1],
                pair[0]
            );
        }
        assert_eq!(
            compare_project_type(&ptype("Worlds"), &ptype("Worlds")),
            Ordering::Equal
        );
    }

    #[test]
    fn compare_unity_version_string_orders_like_the_old_ui() {
        use std::cmp::Ordering;
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "2019.4.31f1"),
            Ordering::Greater
        );
        assert_eq!(
            compare_unity_version_string("2019.4.31f1", "2022.3.62f1"),
            Ordering::Less
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "2022.3.62f1"),
            Ordering::Equal
        );
        // The Manage-or-Migrate threshold: unity older than 2018.0.0f0.
        assert_eq!(
            compare_unity_version_string("2017.4.40f1", "2018.0.0f0"),
            Ordering::Less
        );
        // Channel order a < b < f(=c) < p < x, increment last, china ignored.
        assert_eq!(
            compare_unity_version_string("2022.3.62a1", "2022.3.62b1"),
            Ordering::Less
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62b1", "2022.3.62f1"),
            Ordering::Less
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "2022.3.62c1"),
            Ordering::Equal
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "2022.3.62p1"),
            Ordering::Less
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "2022.3.63f1"),
            Ordering::Less
        );
        // Unparseable versions sort after every parseable one; two
        // unparseable strings compare as text.
        assert_eq!(
            compare_unity_version_string("nonsense", "2022.3.62f1"),
            Ordering::Greater
        );
        assert_eq!(
            compare_unity_version_string("2022.3.62f1", "nonsense"),
            Ordering::Less
        );
        assert_eq!(compare_unity_version_string("aaa", "bbb"), Ordering::Less);
        assert_eq!(compare_unity_version_string("aaa", "aaa"), Ordering::Equal);
    }

    #[test]
    fn day_and_date_strings_format_utc_components() {
        // dayToString / dateToString on the fixture timestamps; the old UI's
        // committed artifacts were captured in UTC, so UTC is the reference
        // zone for parity.
        assert_eq!(day_string(1_749_043_200_000), "2025-06-04");
        assert_eq!(day_string(1_746_364_800_000), "2025-05-04");
        assert_eq!(day_string(1_600_000_000_000), "2020-09-13");
        assert_eq!(day_string(1_781_481_600_000), "2026-06-15");
        assert_eq!(date_string(1_749_043_200_000), "2025-06-04 13:20:00");
        assert_eq!(date_string(1_600_000_000_000), "2020-09-13 12:26:40");
        // Zero-padded single-digit components.
        assert_eq!(day_string(946_684_800_000), "2000-01-01");
    }

    #[test]
    fn format_date_offset_matches_the_old_ui_buckets() {
        // formatDateOffset against the frozen clock; the populated scenarios'
        // committed strings ("12 hours ago", "2 days ago", "1 year ago") must
        // fall out of these buckets.
        assert_eq!(
            format_date_offset(1_781_481_600_000, NOW_MS),
            ("general:last modified:hours", 12)
        );
        assert_eq!(
            format_date_offset(1_781_308_800_000, NOW_MS),
            ("general:last modified:days", 2)
        );
        assert_eq!(
            format_date_offset(1_743_523_200_000, NOW_MS),
            ("general:last modified:years", 1)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 30_000, NOW_MS),
            ("general:last modified:moments", 0)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 5 * 60_000, NOW_MS),
            ("general:last modified:minutes", 5)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 2 * 3_600_000, NOW_MS),
            ("general:last modified:hours", 2)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 3 * 86_400_000, NOW_MS),
            ("general:last modified:days", 3)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 10 * 86_400_000, NOW_MS),
            ("general:last modified:weeks", 1)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 45 * 86_400_000, NOW_MS),
            ("general:last modified:months", 1)
        );
        assert_eq!(
            format_date_offset(NOW_MS - 400 * 86_400_000, NOW_MS),
            ("general:last modified:years", 1)
        );
        // A future date takes the same buckets with a negative count, exactly
        // like JS's Math.floor on the signed diff.
        assert_eq!(
            format_date_offset(NOW_MS + 3_600_000, NOW_MS),
            ("general:last modified:hours", -1)
        );
    }

    #[test]
    fn sorting_parsing_and_toggles_mirror_the_old_ui() {
        // environmentGetProjectSorting defaults to lastModified; an unknown
        // value falls back to it too.
        assert_eq!(
            parse_sorting("lastModified"),
            Sorting::new(SortingKey::LastModified, false)
        );
        assert_eq!(
            parse_sorting("nameReversed"),
            Sorting::new(SortingKey::Name, true)
        );
        assert_eq!(
            parse_sorting("nonsense"),
            Sorting::new(SortingKey::LastModified, false)
        );
        assert!(is_sorting("createdAtReversed"));
        assert!(!is_sorting("nonsense"));

        // Header click: same key reverses, reversed key returns, other key
        // selects ascending.
        assert_eq!(
            toggle_sorting(
                Sorting::new(SortingKey::LastModified, false),
                SortingKey::Name
            )
            .as_config(),
            "name"
        );
        assert_eq!(
            toggle_sorting(Sorting::new(SortingKey::Name, true), SortingKey::Name).as_config(),
            "name"
        );
        assert_eq!(
            toggle_sorting(Sorting::new(SortingKey::Name, false), SortingKey::Name).as_config(),
            "nameReversed"
        );

        // Grid: the select keeps the direction flag, the arrow button flips it.
        assert_eq!(
            grid_sorting_key_change(Sorting::new(SortingKey::Name, true), SortingKey::Unity)
                .as_config(),
            "unityReversed"
        );
        assert_eq!(
            grid_sorting_key_change(Sorting::new(SortingKey::Name, false), SortingKey::Unity)
                .as_config(),
            "unity"
        );
        assert_eq!(
            grid_toggle_order(Sorting::new(SortingKey::Name, true)).as_config(),
            "name"
        );
        assert_eq!(
            grid_toggle_order(Sorting::new(SortingKey::Name, false)).as_config(),
            "nameReversed"
        );
    }

    #[test]
    fn view_mode_toggle_flips_list_and_grid() {
        // index.tsx: `List` becomes `Grid`, anything else becomes `List`.
        // The typed model normalizes at the boundary — an unknown config
        // value is `List` — so the toggle only ever sees the two modes.
        assert_eq!(ViewMode::from_config("List").toggle(), ViewMode::Grid);
        assert_eq!(ViewMode::from_config("Grid").toggle(), ViewMode::List);
        assert_eq!(
            ViewMode::from_config("nonsense"),
            ViewMode::List,
            "an unknown config value renders as List"
        );
    }

    #[test]
    fn mismatch_dialog_opens_only_while_undecided_with_a_mismatch() {
        // index.tsx: the dialog opens while undecided and the fixture carries
        // only-in-VCC/only-in-ALCOM projects; once decided it stays put.
        assert_eq!(mismatch_dialog_next(2, 1, None), Some(true));
        assert_eq!(mismatch_dialog_next(0, 0, None), None);
        assert_eq!(mismatch_dialog_next(0, 1, None), Some(true));
        assert_eq!(mismatch_dialog_next(1, 0, Some(false)), Some(false));
        assert_eq!(mismatch_dialog_next(0, 0, Some(true)), Some(true));
        // After "apply", the state resets to undecided and re-opens if the
        // mismatch is still there.
        assert_eq!(mismatch_dialog_next(1, 1, None), Some(true));
    }

    #[test]
    fn search_matches_name_or_display_name_case_insensitively() {
        let projects = fixture_projects();
        assert!(matches_search(&projects[1], "cool"));
        assert!(matches_search(&projects[1], "myworld"));
        assert!(matches_search(&projects[0], "avatar"));
        assert!(!matches_search(&projects[2], "avatar"));
        assert!(matches_search(&projects[0], ""));
    }

    #[test]
    fn sort_search_pipeline_orders_the_fixture_like_the_old_ui() {
        let projects = fixture_projects();
        let default = parse_sorting("lastModified");

        // Default: last modified descending (AvatarWorld 12h, MyWorld 2d,
        // SDK2World 1y) — the committed populated baselines' row order.
        let names: Vec<&str> = sort_search_projects(&projects, "", default)
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["AvatarWorld", "MyWorld", "SDK2World"]);

        // Created at sorts DESCENDING in the old UI (`createdAt` case);
        // the Reversed variant is its own ascending comparator.
        let names: Vec<&str> = sort_search_projects(&projects, "", parse_sorting("createdAt"))
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["AvatarWorld", "MyWorld", "SDK2World"]);
        let names: Vec<&str> =
            sort_search_projects(&projects, "", parse_sorting("createdAtReversed"))
                .iter()
                .map(|p| p.name())
                .collect();
        assert_eq!(names, ["SDK2World", "MyWorld", "AvatarWorld"]);

        // Name ascending uses the display name when set: "AvatarWorld",
        // "My Cool World", "SDK2World".
        let names: Vec<&str> = sort_search_projects(&projects, "", parse_sorting("name"))
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["AvatarWorld", "MyWorld", "SDK2World"]);

        // Type ascending: avatars before worlds before legacy sdk2.
        let names: Vec<&str> = sort_search_projects(&projects, "", parse_sorting("type"))
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["AvatarWorld", "MyWorld", "SDK2World"]);

        // Unity ascending: 2019 before 2022.
        let names: Vec<&str> = sort_search_projects(&projects, "", parse_sorting("unity"))
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["SDK2World", "AvatarWorld", "MyWorld"]);

        // The search filter runs before sorting and keeps the sort order;
        // every fixture project name contains "world".
        let names: Vec<&str> = sort_search_projects(&projects, "world", default)
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["AvatarWorld", "MyWorld", "SDK2World"]);
        // Display names are searched too, case-insensitively.
        let names: Vec<&str> = sort_search_projects(&projects, "MY", default)
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["MyWorld"]);

        // Favorites float to the top, stable within their group.
        let mut favorited = fixture_projects();
        favorited[2] = project(json!({
            "name": "SDK2World",
            "path": "/home/tester/Projects/SDK2World",
            "project_type": "LegacySdk2",
            "unity": "2019.4.31f1",
            "unity_revision": null,
            "last_modified": 1_743_523_200_000i64,
            "created_at": 1_600_000_000_000i64,
            "display_name": null,
            "favorite": true,
            "is_exists": true,
            "is_valid": true,
        }));
        let names: Vec<&str> = sort_search_projects(&favorited, "", default)
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["SDK2World", "AvatarWorld", "MyWorld"]);
    }
}
