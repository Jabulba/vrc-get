/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Unity launch and migration prerequisites, including Rosetta and libxml2.

use crate::{app::AppEnv, i18n::Values};
use alcom_core::{
    config::Libxml2MissingAction,
    error::RustError,
    unity_dependency::{
        MissingUnityDependency,
        libxml2::{Libxml2Solution, SavedLibxml2Package},
    },
};

/// Why the dependency dialog is open — the two
/// `confirmUnityDependencies` call sites (`lib/open-unity.tsx:173` and
/// `app/_main/projects/manage/-unity-migration.tsx:129`).
pub(crate) enum UnityDependencyOrigin {
    /// The ordinary launch; the check runs with the old default
    /// `batchMode: false` and a continue launches the editor.
    Launch { project_path: String },
    /// The manage migration; the check runs with `{ batchMode: true }`
    /// and a continue advances the migration.
    Migration,
}

impl UnityDependencyOrigin {
    /// The old `batchMode` argument: only the migration passes `true`
    /// (Unity runs with `-batchmode` there).
    pub(crate) fn batch_mode(&self) -> bool {
        matches!(self, Self::Migration)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DependencyStep {
    Initial,
    /// The helper asked macOS for an installer. Only a fresh dependency
    /// check can tell us whether the user completed the installation.
    RosettaRequested,
    RosettaRequestFailed,
    StillMissing,
}

/// The dialog's state (`MissingUnityDependencyDialog`'s locals plus the
/// per-item states the old component tree keeps in React state).
pub(crate) struct UnityDependencyDialogState {
    /// Which flow the check gates.
    pub(crate) origin: UnityDependencyOrigin,
    /// The Unity installation under check (`CheckTarget.unityPath`).
    pub(crate) unity_path: String,
    /// Its version, when known (`CheckTarget.unityVersion`).
    pub(crate) unity_version: Option<String>,
    /// What the last check found — drives the body and the title.
    pub(crate) missing: MissingUnityDependency,
    pub(crate) step: DependencyStep,
    pub(crate) rosetta_options_open: bool,
    // Dropping this dialog cancels its callbacks, even if another project
    // immediately opens a new dependency dialog.
    pub(crate) rechecking: Option<gpui::Task<()>>,
    pub(crate) installing_rosetta: Option<gpui::Task<()>>,
    /// The accordion's open item index (radix `type="single"
    /// collapsible`): `None` = all collapsed. The old `defaultValue`
    /// opens the first solution.
    pub(crate) accordion_open: Option<usize>,
    /// The per-solution saved packages (the old `Libxml2SavePackage`'s
    /// `save.data`). The old `forceMount` keeps them while an item is
    /// collapsed; the gpui state lives in the view and is kept the same
    /// way.
    pub(crate) saved_packages: Vec<Option<SavedLibxml2Package>>,
    /// The save mutation's pending solution index (the old
    /// `save.isPending`).
    pub(crate) saving_package: Option<usize>,
}

impl UnityDependencyDialogState {
    /// A fresh dialog for `missing`: the first solution starts open (the
    /// old `defaultValue={solutions[0]?.type}`) and no package is saved.
    pub(crate) fn new(
        origin: UnityDependencyOrigin,
        unity_path: String,
        unity_version: Option<String>,
        missing: MissingUnityDependency,
    ) -> Self {
        let mut state = Self {
            origin,
            unity_path,
            unity_version,
            missing,
            step: DependencyStep::Initial,
            rosetta_options_open: false,
            rechecking: None,
            installing_rosetta: None,
            accordion_open: None,
            saved_packages: Vec::new(),
            saving_package: None,
        };
        state.reset_solutions();
        state
    }

    pub(crate) fn busy(&self) -> bool {
        self.rechecking.is_some() || self.installing_rosetta.is_some()
    }

    pub(crate) fn rosetta_request_finished(&mut self, success: bool) {
        self.installing_rosetta = None;
        self.rosetta_options_open = false;
        self.step = if success {
            DependencyStep::RosettaRequested
        } else {
            DependencyStep::RosettaRequestFailed
        };
    }

    pub(crate) fn rechecked_missing(&mut self, missing: MissingUnityDependency) {
        self.rechecking = None;
        if self.same_type(&missing) {
            self.step = DependencyStep::StillMissing;
            self.rosetta_options_open = matches!(missing, MissingUnityDependency::Rosetta);
        } else {
            self.adopt_missing(missing);
        }
    }

    /// The old `result?.type === missing.type`: the discriminant decides
    /// whether the re-check keeps the dialog on its warning or swaps the
    /// body.
    fn same_type(&self, other: &MissingUnityDependency) -> bool {
        matches!(
            (&self.missing, other),
            (
                MissingUnityDependency::Rosetta,
                MissingUnityDependency::Rosetta
            ) | (
                MissingUnityDependency::Libxml2 { .. },
                MissingUnityDependency::Libxml2 { .. }
            )
        )
    }

    /// Adopts a re-check's fresh missing data. The old flow closed the
    /// dialog (`close("rechecked")`) and let the loop reopen it with the
    /// new props — a fresh component — so every per-solution state
    /// resets here too.
    fn adopt_missing(&mut self, missing: MissingUnityDependency) {
        self.missing = missing;
        self.reset_solutions();
    }

    /// Resets the per-solution states and the accordion default.
    fn reset_solutions(&mut self) {
        let count = self.solutions().map_or(0, <[Libxml2Solution]>::len);
        self.step = DependencyStep::Initial;
        self.rosetta_options_open = false;
        self.saving_package = None;
        self.saved_packages.resize(count, None);
        self.accordion_open = (count > 0).then_some(0);
    }

    /// The libxml2 solutions, when the missing dependency is one.
    pub(crate) fn solutions(&self) -> Option<&[Libxml2Solution]> {
        match &self.missing {
            MissingUnityDependency::Libxml2 { solutions } => Some(solutions),
            MissingUnityDependency::Rosetta => None,
        }
    }

    /// The solution at `index`, for the save button's deb/rpm dispatch.
    pub(crate) fn solution_at(&self, index: usize) -> Option<&Libxml2Solution> {
        self.solutions().and_then(|solutions| solutions.get(index))
    }
}

/// The old `setLibxml2MissingAction`'s core half
/// (`unity-dependency.tsx:87`): the save itself — the failure toast is
/// the caller's (the old helper toasts and returns `false`).
pub(crate) async fn set_libxml2_missing_action(
    env: &AppEnv,
    action: Libxml2MissingAction,
) -> Result<(), RustError> {
    let mut guard = env.config.load_mut().await?;
    guard.libxml2_missing_action = action;
    guard.save().await?;
    Ok(())
}

/// The old `unityDependencyInstallRosetta` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:40`).
pub(crate) async fn install_rosetta() -> Result<(), RustError> {
    #[cfg(target_os = "macos")]
    {
        alcom_core::unity_dependency::rosetta::install(&alcom_core::os::UnityDependencyOs).await?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(RustError::unrecoverable_str("Rosetta is only for macOS"))
    }
}

/// The old `unityDependencySaveLibxml2DebPackage` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:54`).
pub(crate) async fn save_libxml2_deb_package() -> Result<SavedLibxml2Package, RustError> {
    #[cfg(feature = "libxml2-deb-package")]
    {
        Ok(alcom_core::unity_dependency::libxml2::deb_package::save().await?)
    }
    #[cfg(not(feature = "libxml2-deb-package"))]
    {
        Err(RustError::unrecoverable_str(
            "the .deb package for libxml2 is not built in",
        ))
    }
}

/// The old `unityDependencySaveLibxml2RpmPackage` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:66`).
pub(crate) async fn save_libxml2_rpm_package() -> Result<SavedLibxml2Package, RustError> {
    #[cfg(feature = "libxml2-rpm-package")]
    {
        Ok(alcom_core::unity_dependency::libxml2::rpm_package::save().await?)
    }
    #[cfg(not(feature = "libxml2-rpm-package"))]
    {
        Err(RustError::unrecoverable_str(
            "the .rpm package for libxml2 is not built in",
        ))
    }
}

pub(crate) fn solution_title(solution: &Libxml2Solution) -> (&'static str, Values) {
    // The title per solution (the old `Libxml2SolutionView` switch's
    // `title` props).
    match solution {
        Libxml2Solution::PacmanLibxml2Legacy => (
            "projects:dialog:libxml2 install package title",
            Values::new().var("package", "libxml2-legacy"),
        ),
        Libxml2Solution::DnfCompatPackage { package } => (
            "projects:dialog:libxml2 install package title",
            Values::new().var("package", package.clone()),
        ),
        Libxml2Solution::DebPackage => (
            "projects:dialog:libxml2 symlink deb package title",
            Values::new(),
        ),
        Libxml2Solution::RpmPackage => (
            "projects:dialog:libxml2 symlink rpm package title",
            Values::new(),
        ),
        Libxml2Solution::Bundled => ("projects:dialog:libxml2 bundled title", Values::new()),
        Libxml2Solution::ManualSymlink { .. } => (
            "projects:dialog:libxml2 create symlink title",
            Values::new(),
        ),
    }
}

pub(crate) fn package_command(solution: &Libxml2Solution) -> Option<(&str, String)> {
    match solution {
        Libxml2Solution::PacmanLibxml2Legacy => {
            Some(("libxml2-legacy", "sudo pacman -S libxml2-legacy".to_owned()))
        }
        Libxml2Solution::DnfCompatPackage { package } => {
            Some((package, format!("sudo dnf install {package}")))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libxml2(solutions: Vec<Libxml2Solution>) -> MissingUnityDependency {
        MissingUnityDependency::Libxml2 { solutions }
    }

    fn state(missing: MissingUnityDependency) -> UnityDependencyDialogState {
        UnityDependencyDialogState::new(
            UnityDependencyOrigin::Launch {
                project_path: "/p".into(),
            },
            "/u".into(),
            None,
            missing,
        )
    }

    #[test]
    fn new_opens_the_first_solution_and_reserves_its_slot() {
        // The old `defaultValue={solutions[0]?.type}`.
        let state = state(libxml2(vec![
            Libxml2Solution::DebPackage,
            Libxml2Solution::Bundled,
        ]));
        assert_eq!(state.accordion_open, Some(0));
        assert_eq!(state.saved_packages.len(), 2);
        assert!(state.saved_packages.iter().all(Option::is_none));
        assert_eq!(state.step, DependencyStep::Initial);
        assert!(!state.busy());
        assert_eq!(state.saving_package, None);
    }

    #[test]
    fn new_without_solutions_starts_collapsed() {
        let empty = state(libxml2(Vec::new()));
        assert_eq!(empty.accordion_open, None);
        assert!(empty.saved_packages.is_empty());

        let rosetta = state(MissingUnityDependency::Rosetta);
        assert_eq!(rosetta.accordion_open, None);
        assert!(rosetta.saved_packages.is_empty());
        assert_eq!(rosetta.solution_at(0), None);
    }

    #[test]
    fn batch_mode_only_for_the_migration() {
        // The old `{ batchMode: true }` in `-unity-migration.tsx` only.
        assert!(!state(libxml2(Vec::new())).origin.batch_mode());
        let migration = UnityDependencyDialogState::new(
            UnityDependencyOrigin::Migration,
            "/u".into(),
            None,
            MissingUnityDependency::Rosetta,
        );
        assert!(migration.origin.batch_mode());
    }

    #[test]
    fn same_type_compares_the_discriminant_only() {
        // The old `result?.type === missing.type`: the solutions'
        // contents do not matter, only the missing type.
        let dialog = state(libxml2(vec![Libxml2Solution::Bundled]));
        assert!(dialog.same_type(&libxml2(Vec::new())));
        assert!(dialog.same_type(&libxml2(vec![Libxml2Solution::DebPackage])));
        assert!(!dialog.same_type(&MissingUnityDependency::Rosetta));

        let rosetta = state(MissingUnityDependency::Rosetta);
        assert!(rosetta.same_type(&MissingUnityDependency::Rosetta));
        assert!(!rosetta.same_type(&libxml2(Vec::new())));
    }

    #[test]
    fn rosetta_retry_clears_the_warning_and_does_not_leak_into_other_dependencies() {
        let mut dialog = state(MissingUnityDependency::Rosetta);
        dialog.rechecked_missing(MissingUnityDependency::Rosetta);
        assert_eq!(dialog.step, DependencyStep::StillMissing);
        assert!(dialog.rosetta_options_open);

        dialog.rosetta_request_finished(true);
        assert_eq!(dialog.step, DependencyStep::RosettaRequested);
        assert!(!dialog.rosetta_options_open);

        dialog.rechecked_missing(MissingUnityDependency::Rosetta);
        dialog.rechecked_missing(libxml2(vec![Libxml2Solution::Bundled]));
        assert_eq!(dialog.step, DependencyStep::Initial);
        assert!(!dialog.rosetta_options_open);
        assert_eq!(dialog.accordion_open, Some(0));
    }

    #[test]
    fn adopt_missing_resets_the_per_solution_state() {
        // The old flow closed and reopened the dialog with the fresh
        // props (`close("rechecked")` + the loop), so a fresh component
        // state: everything per-solution resets, the first item reopens.
        let mut dialog = state(libxml2(vec![
            Libxml2Solution::DebPackage,
            Libxml2Solution::Bundled,
        ]));
        dialog.accordion_open = None;
        dialog.step = DependencyStep::StillMissing;
        dialog.saving_package = Some(1);
        dialog.adopt_missing(libxml2(vec![Libxml2Solution::RpmPackage]));
        assert_eq!(dialog.accordion_open, Some(0));
        assert_eq!(dialog.step, DependencyStep::Initial);
        assert_eq!(dialog.saving_package, None);
        assert_eq!(dialog.saved_packages.len(), 1);
        assert!(dialog.saved_packages[0].is_none());
        assert_eq!(dialog.solution_at(0), Some(&Libxml2Solution::RpmPackage));
    }
}
