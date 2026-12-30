/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! System components some Unity versions need but the OS does not provide by default.
//! Unity fails to start in confusing ways without them, so we check before launching Unity.

use crate::config::Libxml2MissingAction;
use futures::future::BoxFuture;
use serde::Serialize;
use std::io;
use std::path::Path;
use vrc_get_vpm::unity_hub;
use vrc_get_vpm::version::{ReleaseType, UnityVersion};

/// OS capabilities that the dependency checks and installers need.
///
/// The GUI layer injects an implementation backed by its platform-specific OS functions;
/// this crate never calls platform APIs directly.
pub trait UnityDependencyOs: Send + Sync {
    /// Whether `path` is on a read-only mount.
    fn is_read_only_mount(&self, path: &Path) -> bool;

    /// Whether `path` is on a mount that disallows executing files.
    fn is_noexec(&self, path: &Path) -> bool;

    /// Launches a macOS `.app` bundle, e.g. to trigger the Rosetta installation.
    ///
    /// Only called on macOS; the default implementation always fails.
    fn launch_app_bundle<'a>(&self, bundle: &'a Path) -> BoxFuture<'a, io::Result<()>> {
        let _ = bundle;
        Box::pin(std::future::ready(Err(io::Error::other(
            "launching app bundles is only supported on macOS",
        ))))
    }
}

#[allow(dead_code)]
pub mod libxml2;
#[cfg(target_os = "macos")]
pub mod rosetta;

#[cfg(target_os = "linux")]
pub use libxml2::libxml2_library_dir_for_launch;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type")]
#[allow(dead_code)]
pub enum MissingUnityDependency {
    Rosetta,
    Libxml2 {
        solutions: Vec<libxml2::Libxml2Solution>,
    },
}

/// `version` is taken from the caller if known, since some platforms can only guess it from the path.
/// Failures in checking are logged and treated as nothing missing, so they never block launching Unity.
pub async fn check(
    unity_path: &Path,
    version: Option<UnityVersion>,
    batch_mode: bool,
    libxml2_action: Libxml2MissingAction,
    os: &dyn UnityDependencyOs,
) -> Option<MissingUnityDependency> {
    let app_path = unity_hub::get_app_path(unity_path)?;
    let version = match version {
        Some(version) => Some(version),
        None => match unity_hub::load_unity_version(app_path).await {
            Ok(version) => Some(version),
            Err(e) => {
                log::warn!("failed to load unity version of {app_path:?}: {e}");
                None
            }
        },
    };

    #[cfg(target_os = "macos")]
    if rosetta::is_missing(app_path, version, batch_mode).await {
        return Some(MissingUnityDependency::Rosetta);
    }

    #[cfg(target_os = "linux")]
    if libxml2::effective_libxml2_action(libxml2_action) == Libxml2MissingAction::Ask
        && let Some(solutions) = libxml2::find_solutions_if_missing(version, os).await
    {
        return Some(MissingUnityDependency::Libxml2 { solutions });
    }

    let _ = (version, batch_mode, libxml2_action, os);

    None
}

/// `fixed` lists the first fixed version of each minor release line.
/// Release lines newer than all of them are fixed, and lines between them are not.
pub fn fixed_in(version: Option<UnityVersion>, fixed: &[UnityVersion]) -> bool {
    let Some(version) = version else {
        return false;
    };
    let line = |v: UnityVersion| (v.major(), v.minor());
    if let Some(&first_fixed) = fixed.iter().find(|&&f| line(f) == line(version)) {
        version >= first_fixed
    } else {
        fixed.iter().all(|&f| line(f) < line(version))
    }
}

// UUM-104562: Unity asks to install Rosetta by itself since these versions.
// The dialog is cancelled in batch mode, so Unity just crashes there.
const UNITY_PROMPTS_ROSETTA_SINCE: &[UnityVersion] = &[
    UnityVersion::new_f1(2022, 3, 63),
    UnityVersion::new_f1(6000, 0, 50),
    UnityVersion::new(6000, 1, 4, ReleaseType::Normal, 1),
    UnityVersion::new(6000, 2, 0, ReleaseType::Beta, 2),
];

/// Whether the Rosetta check may be skipped because Unity itself prompts to
/// install Rosetta since `UNITY_PROMPTS_ROSETTA_SINCE` — but never in batch
/// mode, where Unity's own prompt is cancelled (see the const's comment).
/// The old UI's migration flow checks with `batchMode: true`
/// (`-unity-migration.tsx`'s `confirmUnityDependencies` call) for exactly
/// this reason.
pub fn rosetta_check_skippable(version: Option<UnityVersion>, batch_mode: bool) -> bool {
    !batch_mode && fixed_in(version, UNITY_PROMPTS_ROSETTA_SINCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_in_release_lines() {
        let fixed = [
            UnityVersion::parse("2022.3.63f1").unwrap(),
            UnityVersion::parse("6000.0.50f1").unwrap(),
            UnityVersion::parse("6000.1.4f1").unwrap(),
            UnityVersion::parse("6000.2.0b2").unwrap(),
        ];
        let check = |v: &str| fixed_in(UnityVersion::parse(v), &fixed);
        assert!(!check("2021.3.45f2"));
        assert!(!check("2022.3.22f1"));
        assert!(!check("2022.3.62f2"));
        assert!(check("2022.3.63f1"));
        assert!(!check("2023.2.20f1"));
        assert!(!check("6000.0.49f1"));
        assert!(check("6000.0.50f1"));
        assert!(!check("6000.1.3f1"));
        assert!(check("6000.1.4f1"));
        assert!(!check("6000.2.0b1"));
        assert!(check("6000.2.0b2"));
        assert!(check("6000.3.1f1"));
        assert!(check("7000.0.0f1"));
        assert!(!check("invalid"));
    }

    /// Ticket #027 contract: the batch-mode exception to the Rosetta skip —
    /// the old UI's migration flow checks with `batchMode: true`
    /// (`-unity-migration.tsx`); the rationale is the const's comment above.
    #[test]
    fn rosetta_skip_never_applies_in_batch_mode() {
        let v = |s: &str| UnityVersion::parse(s).unwrap();
        // Versions from which Unity prompts to install Rosetta itself.
        assert!(rosetta_check_skippable(Some(v("2022.3.63f1")), false));
        assert!(rosetta_check_skippable(Some(v("6000.2.0b2")), false));
        // Batch mode never skips: the prompt is cancelled and Unity crashes.
        assert!(!rosetta_check_skippable(Some(v("2022.3.63f1")), true));
        assert!(!rosetta_check_skippable(Some(v("6000.2.0b2")), true));
        // Versions before the fix line are checked in either mode.
        assert!(!rosetta_check_skippable(Some(v("2022.3.62f1")), false));
        assert!(!rosetta_check_skippable(Some(v("2022.3.62f1")), true));
        // An unknown version is never skipped.
        assert!(!rosetta_check_skippable(None, false));
        assert!(!rosetta_check_skippable(None, true));
    }
}
