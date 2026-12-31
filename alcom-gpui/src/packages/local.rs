// SPDX-License-Identifier: MPL-2.0

//! Local folders are identified by their full path. Installed packages only
//! record the package ID and version, so usage cannot prove a folder of origin.

use super::*;
use crate::manage::rows::compatible_with_unity;
use alcom_core::{
    dto::{TauriBasePackageInfo, TauriVersion},
    operations::{load_project, packages::set_hide_local_user_packages, projects::TauriProject},
};
use gpui::ScrollHandle;
use std::collections::{HashMap, HashSet};
use vrc_get_vpm::environment::UserPackageCollection;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    InUse,
    Unused,
}

pub(crate) struct Menu {
    pub path: String,
    pub position: Point<Pixels>,
    pub projects: bool,
    pub focus: FocusHandle,
}

pub(crate) struct Choice {
    pub path: PathBuf,
    pub package: Result<TauriBasePackageInfo, &'static str>,
    pub selected: bool,
}

pub(crate) struct ProjectUsage {
    pub unity: (u16, u8),
    pub installed: HashMap<String, TauriVersion>,
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub native: bool,
    pub filter: Filter,
    pub scroll: ScrollHandle,
    pub expanded: Option<String>,
    pub menu: Option<Menu>,
    pub review: Option<Vec<Choice>>,
    pub focus: Option<FocusHandle>,
    pub reveal: Option<gpui::ScrollAnchor>,
    pub(super) adding: Option<String>,
    pub(super) removing: Option<String>,
    library_unavailable: bool,
    projects: Vec<String>,
    usage: HashMap<String, ProjectUsage>,
    scan: Option<Slot<(), HashMap<String, ProjectUsage>>>,
    candidates: Option<Slot<(), Vec<Choice>>>,
    visibility: Option<Slot<(), ()>>,
}

impl Workspace {
    pub fn checking(&self) -> bool {
        self.scan.is_some()
    }
    pub fn skipped(&self) -> usize {
        if self.checking() {
            0
        } else {
            self.projects.len().saturating_sub(self.usage.len())
        }
    }
    pub fn usage_known(&self) -> bool {
        !self.library_unavailable && !self.checking() && self.skipped() == 0
    }
    pub fn choosing(&self) -> bool {
        self.candidates.is_some()
    }
    pub fn saving_visibility(&self) -> bool {
        self.visibility.is_some()
    }
    pub fn invalidate(&mut self) {
        if let Some(slot) = self.scan.take() {
            slot.token.cancel();
        }
        self.projects.clear();
        self.usage.clear();
    }
    pub fn dismiss(&mut self) {
        if let Some(slot) = self.candidates.take() {
            slot.token.cancel();
        }
        self.review = None;
        self.focus = None;
        self.menu = None;
    }
    #[cfg(test)]
    pub(crate) fn seed(&mut self, projects: Vec<String>, usage: HashMap<String, ProjectUsage>) {
        self.invalidate();
        self.projects = projects;
        self.usage = usage;
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.invalidate();
        self.dismiss();
    }
}

// Bound concurrent Unity project reads and never fetch a repository to count
// usage. JoinSet aborts outstanding reads if the user leaves the screen.
async fn scan_projects(paths: Vec<String>) -> Result<HashMap<String, ProjectUsage>, RustError> {
    let mut work = paths.into_iter();
    let mut scans = tokio::task::JoinSet::new();
    let mut results = HashMap::new();
    loop {
        while scans.len() < 4 {
            let Some(path) = work.next() else { break };
            scans.spawn(async move {
                let project = load_project(path.clone()).await.ok()?;
                let unity = project.unity_version();
                let installed = project
                    .installed_packages()
                    .map(|(id, p)| (id.to_owned(), TauriVersion::from(p.version())))
                    .collect();
                Some((
                    path,
                    ProjectUsage {
                        unity: (unity.major(), unity.minor()),
                        installed,
                    },
                ))
            });
        }
        match scans.join_next().await {
            None => break,
            Some(Ok(Some((path, usage)))) => {
                results.insert(path, usage);
            }
            Some(Ok(None)) => {}
            Some(Err(error)) => {
                return Err(RustError::Unrecoverable {
                    message: error.to_string(),
                });
            }
        }
    }
    Ok(results)
}

async fn inspect_folders(env: AppEnv, paths: Vec<PathBuf>) -> Result<Vec<Choice>, RustError> {
    let mut seen: HashSet<PathBuf> = env
        .settings
        .load(&env.io)
        .await?
        .user_package_folders()
        .iter()
        .cloned()
        .collect();
    let mut choices = Vec::with_capacity(paths.len());
    for path in paths {
        let package = if !path.is_absolute() || path.to_str().is_none() {
            Err("local.unsupported_path")
        } else if !seen.insert(path.clone()) {
            Err("packages.already_added")
        } else {
            match UserPackageCollection::load_manifest(&env.io, &path).await {
                Ok(Some(manifest)) => Ok(TauriBasePackageInfo::new(&manifest)),
                Ok(None) => Err("local.missing_package_json"),
                Err(_) => Err("local.invalid_or_unreadable_package_json"),
            }
        };
        choices.push(Choice {
            selected: package.is_ok(),
            path,
            package,
        });
    }
    Ok(choices)
}

#[derive(Default)]
pub(crate) struct Results<'a> {
    pub counts: [usize; 3],
    pub rows: Vec<Row<'a>>,
}
pub(crate) struct Row<'a> {
    pub folder: &'a TauriUserPackage,
    pub installed: Vec<(&'a TauriProject, String)>,
    pub available: Vec<&'a TauriProject>,
    pub version: String,
    pub ambiguous: bool,
}

impl PackagesScreen {
    pub(crate) fn poll_local(&mut self, projects: &[&TauriProject], library_ready: bool) {
        self.local.native = true;
        self.local.library_unavailable = !library_ready;
        if self.user_packages.data().is_some_and(|p| !p.is_empty())
            && !self
                .local
                .projects
                .iter()
                .map(String::as_str)
                .eq(projects.iter().map(|p| p.path()))
        {
            self.local.invalidate();
            self.local.projects = projects.iter().map(|p| p.path().to_owned()).collect();
            self.local.scan = Some(self.spawn_op(scan_projects(self.local.projects.clone())));
        }
        match poll_slot(&mut self.local.scan) {
            Drained::Finished(Ok(usage)) => self.local.usage = usage,
            Drained::Finished(Err(error)) => self.push_effect(PackagesEffect::Thrown(error)),
            _ => {}
        }
        match poll_slot(&mut self.local.candidates) {
            Drained::Finished(Ok(choices)) => self.local.review = Some(choices),
            Drained::Finished(Err(error)) => {
                self.local.dismiss();
                self.push_effect(PackagesEffect::Thrown(error));
            }
            _ => {}
        }
        if let Drained::Finished(Err(error)) = poll_slot(&mut self.local.visibility) {
            self.push_effect(PackagesEffect::Thrown(error));
        }
    }

    pub(crate) fn local_dialog_open(&self) -> bool {
        self.local.choosing()
            || self.local.review.is_some()
            || matches!(self.dialog, Some(PackagesDialog::RemoveUserPackage(_)))
    }

    pub(crate) fn local_busy(&self) -> bool {
        self.add_user_pkg.is_some()
            || self.remove_user_pkg.is_some()
            || self.user_packages_load.is_some()
    }

    pub(crate) fn local_hidden(&self) -> bool {
        self.env.config.get().hide_local_user_packages
    }

    pub(crate) fn toggle_local(&mut self) {
        if self.local.saving_visibility() {
            return;
        }
        let config = self.env.config.clone();
        let hide = !self.local_hidden();
        self.local.visibility =
            Some(self.spawn_op(async move { set_hide_local_user_packages(&config, hide).await }));
    }

    pub(super) fn inspect_user_packages(&mut self, paths: Vec<PathBuf>) {
        self.local.dismiss();
        self.local.candidates = Some(self.spawn_op(inspect_folders(self.env.clone(), paths)));
    }

    pub(crate) fn register_folders(&mut self) {
        if self.local_busy() {
            return;
        }
        let Some(choices) = self.local.review.as_ref() else {
            return;
        };
        let paths: Vec<_> = choices
            .iter()
            .filter(|c| c.selected && c.package.is_ok())
            .filter_map(|c| c.path.to_str().map(str::to_owned))
            .collect();
        let Some(first) = paths.first() else { return };
        self.local.adding = Some(first.clone());
        self.local.dismiss();
        self.add_folders(paths);
    }

    pub(super) fn add_folders(&mut self, paths: Vec<String>) {
        let env = self.env.clone();
        self.add_user_pkg = Some(self.spawn_op(async move {
            alcom_core::operations::packages::add_user_packages(
                &env.settings,
                &env.packages,
                &env.io,
                paths,
            )
            .await
        }));
    }

    pub(crate) fn local_results<'a>(&'a self, projects: &[&'a TauriProject]) -> Results<'a> {
        let Some(folders) = self.user_packages.data() else {
            return Results::default();
        };
        let query = self.search.trim().to_lowercase();
        let matches = |s: &str| s.to_lowercase().contains(&query);
        let mut counts = HashMap::new();
        for f in folders {
            *counts.entry(&f.package.name).or_insert(0usize) += 1;
        }
        let mut result = Results::default();
        let hidden = self.local_hidden();
        for folder in folders {
            let pkg = &folder.package;
            let ambiguous = counts[&pkg.name] > 1
                && folders.iter().any(|f| {
                    f.path != folder.path
                        && f.package.name == pkg.name
                        && f.package.version == pkg.version
                });
            let mut installed = Vec::new();
            let mut available = Vec::new();
            for &project in projects {
                let Some(usage) = self.local.usage.get(project.path()) else {
                    continue;
                };
                if let Some(version) = usage.installed.get(&pkg.name) {
                    // One folder can supply updates for older installs. With
                    // multiple versions, count an install only against its version.
                    if counts[&pkg.name] == 1 || version == &pkg.version {
                        installed.push((project, user_packages::version_string(version)));
                    }
                } else if !hidden && !pkg.is_yanked && compatible_with_unity(pkg, usage.unity) {
                    available.push(project);
                }
            }
            let version = user_packages::version_string(&pkg.version);
            if !query.is_empty()
                && ![
                    user_packages::display_name(folder),
                    &pkg.name,
                    &folder.path,
                    &version,
                ]
                .into_iter()
                .any(matches)
                && !installed
                    .iter()
                    .any(|(project, _)| matches(project.display_name().unwrap_or(project.name())))
            {
                continue;
            }
            // A failed or incomplete scan is not evidence that a package is unused.
            let category = if installed.is_empty() {
                self.local.usage_known().then_some(Filter::Unused)
            } else {
                Some(Filter::InUse)
            };
            result.counts[0] += 1;
            if let Some(filter) = category {
                result.counts[filter as usize] += 1;
            }
            if self.local.filter == Filter::All || Some(self.local.filter) == category {
                result.rows.push(Row {
                    folder,
                    version,
                    installed,
                    available,
                    ambiguous,
                });
            }
        }
        result
    }

    #[cfg(test)]
    pub(crate) fn seed_local(&mut self, folders: Vec<TauriUserPackage>) {
        self.tab = PackagesTab::UserPackages;
        self.repos_load = None;
        self.user_packages_load = None;
        self.user_packages = TabLoad::Loaded(folders);
    }
}
