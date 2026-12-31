// SPDX-License-Identifier: MPL-2.0

//! State and action scope for the native package manager. Selections are package
//! IDs. A review captures the targets once, before the resolver runs.

use super::{
    changes::{RequestedOperation, is_upgrading_majorly},
    rows::{PackageLatestInfo, PackageRowInfo, combine_packages_and_project_details},
    view::{ManageData, ManageScreen, OpPhase},
};
use crate::projects_view::ProjectsView;
use alcom_core::dto::TauriPackage;
use alcom_core::operations::project::TauriPrereleasePreference;
use gpui::{Context, FocusHandle, ListAlignment, ListState, px};
use std::collections::HashSet;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    All,
    Installed,
    Updates,
}

#[derive(Default)]
pub(crate) struct Workspace {
    /// Consumed by the first successful load for a project picked in User Packages.
    pub pending_local: Option<alcom_core::operations::packages::TauriUserPackage>,
    pub tab: Tab,
    pub expanded: Option<String>,
    pub list: Option<ListState>,
    pub keyboard_row: Option<(String, FocusHandle)>,
    pub filters: Option<FocusHandle>,
    pub bulk_menu: Option<FocusHandle>,
    pub review: Review,
    pub backup_path: Option<String>,
    pub filter_saving: bool,
    pub review_focus: Option<FocusHandle>,
}

#[derive(Default)]
pub(crate) struct Results {
    pub visible: Vec<usize>,
    pub counts: [usize; 3],
    pub marked: usize,
    pub selected: usize,
}

impl Results {
    pub fn new(screen: &ManageScreen) -> Self {
        let query = screen.search.trim().to_lowercase();
        let selected = screen
            .selected
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let mut out = Self {
            selected: selected.len(),
            ..Default::default()
        };
        for (i, row) in screen.rows.iter().enumerate() {
            let marked = selected.contains(row.id.as_str());
            if !row.is_listed() {
                continue;
            }
            if !query.is_empty()
                && !row.display_name.to_lowercase().contains(&query)
                && !row.id.to_lowercase().contains(&query)
                && !row
                    .keywords
                    .iter()
                    .chain(&row.sources)
                    .any(|s| s.to_lowercase().contains(&query))
                && !(row.sources.iter().any(|s| s == "User") && "user packages".contains(&query))
            {
                continue;
            }
            let flags = [
                true,
                row.installed.is_some(),
                matches!(row.latest, PackageLatestInfo::Upgradable { .. }),
            ];
            for (count, show) in out.counts.iter_mut().zip(flags) {
                *count += usize::from(show);
            }
            if flags[screen.workspace.tab as usize] {
                out.visible.push(i);
                out.marked += usize::from(marked);
            }
        }
        out
    }

    /// Select all, or shift-extend from the anchor in the currently visible order.
    pub fn mark(&self, screen: &mut ManageScreen, clicked: Option<usize>, shift: bool) {
        let mut ids = screen
            .selected
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let mut range = &self.visible[..];
        let mut checked = self.marked != self.visible.len();
        if let Some(index) = clicked {
            let Some(end) = range.iter().position(|i| *i == index) else {
                return;
            };
            let start = if shift {
                range
                    .iter()
                    .position(|i| Some(&screen.rows[*i].id) == screen.anchor.as_ref())
                    .unwrap_or(end)
            } else {
                end
            };
            range = &range[start.min(end)..=start.max(end)];
            checked = !ids.contains(screen.rows[index].id.as_str());
        }
        for &index in range {
            let id = screen.rows[index].id.as_str();
            if checked {
                ids.insert(id);
            } else {
                ids.remove(id);
            }
        }
        let mut next: Vec<_> = screen
            .selected
            .iter()
            .filter(|id| ids.remove(id.as_str()))
            .cloned()
            .collect();
        next.extend(
            screen
                .rows
                .iter()
                .filter(|row| ids.contains(row.id.as_str()))
                .map(|row| row.id.clone()),
        );
        screen.selected = next;
        screen.anchor = clicked.map(|i| screen.rows[i].id.clone());
    }
}

pub(crate) struct Scope<'a> {
    pub rows: Vec<&'a PackageRowInfo>,
    pub selected: bool,
    pub searched: bool,
}

#[derive(Default)]
pub(crate) struct Summary {
    pub installs: bool,
    pub upgrades: bool,
    pub beta: bool,
    pub installed: bool,
}

impl<'a> Scope<'a> {
    pub fn new(screen: &'a ManageScreen, results: &Results) -> Self {
        let selected = results.selected > 0;
        let rows = if selected {
            let ids = screen
                .selected
                .iter()
                .map(String::as_str)
                .collect::<HashSet<_>>();
            screen
                .rows
                .iter()
                .filter(|row| ids.contains(row.id.as_str()))
                .collect()
        } else {
            results
                .visible
                .iter()
                .map(|&i| &screen.rows[i])
                .filter(|row| row.installed.is_some())
                .collect()
        };
        Self {
            rows,
            selected,
            searched: !screen.search.trim().is_empty() || screen.workspace.tab == Tab::Updates,
        }
    }

    pub fn summary(&self) -> Summary {
        let mut summary = Summary::default();
        for row in &self.rows {
            summary.installed |= row.installed.is_some();
            if let Some(target) = target(row, &row.latest) {
                summary.installs |= row.installed.is_none();
                summary.upgrades |= row.installed.is_some();
                summary.beta |= !target.base.version.pre.is_empty();
            }
        }
        summary
    }

    pub fn installed_ids(&self, reinstall: bool) -> Vec<String> {
        self.rows
            .iter()
            .filter(|r| r.installed.is_some() && (!reinstall || !r.visible_sources.is_empty()))
            .map(|r| r.id.clone())
            .collect()
    }
}

fn target<'a>(row: &PackageRowInfo, latest: &'a PackageLatestInfo) -> Option<&'a TauriPackage> {
    if row.installed.is_some() && !matches!(latest, PackageLatestInfo::Upgradable { .. }) {
        return None;
    }
    latest.pkg()
}

struct Target {
    package: TauriPackage,
    major: bool,
    newer_incompatible: bool,
}

impl Target {
    fn new(row: &PackageRowInfo, latest: &PackageLatestInfo) -> Option<Self> {
        let package = target(row, latest)?;
        let major = row.installed.as_ref().is_some_and(|from| {
            is_upgrading_majorly(&row.id, &from.version, &package.base.version)
        });
        Some(Self {
            package: package.clone(),
            major,
            newer_incompatible: latest.has_unity_incompatible_latest(),
        })
    }
}

#[derive(Default)]
pub(crate) struct Plans {
    stable: Vec<Target>,
    preview: Vec<Target>,
    selected: bool,
}

impl Plans {
    pub fn new(scope: &Scope<'_>, data: &ManageData) -> Self {
        let stable = scope
            .rows
            .iter()
            .filter_map(|r| Target::new(r, &r.stable_latest))
            .collect();
        // Hidden prereleases are still in the package cache. Only fold them on
        // demand. Never change the shared preference to preview a one-off plan.
        let preview = if data.repositories.show_prerelease_packages {
            scope
                .rows
                .iter()
                .filter_map(|r| Target::new(r, &r.latest))
                .collect()
        } else {
            let ids = scope
                .rows
                .iter()
                .map(|row| row.id.as_str())
                .collect::<HashSet<_>>();
            let repos = &data.repositories;
            combine_packages_and_project_details(
                &data.packages,
                Some(&data.details),
                &repos.hidden_user_repositories,
                repos.hide_local_user_packages,
                &repos.user_repositories,
                true,
            )
            .iter()
            .filter(|r| ids.contains(r.id.as_str()))
            .filter_map(|r| Target::new(r, &r.latest))
            .collect()
        };
        Self {
            stable,
            preview,
            selected: scope.selected,
        }
    }

    pub fn has_beta(&self) -> bool {
        self.preview
            .iter()
            .any(|t| !t.package.base.version.pre.is_empty())
    }

    pub fn sdk_breaking(&self, betas: bool) -> bool {
        let targets = if betas { &self.preview } else { &self.stable };
        targets.iter().any(|t| {
            t.major && super::rows::VRCSDK_PACKAGES.contains(&t.package.base.name.as_str())
        })
    }

    pub fn has_major(&self) -> bool {
        self.stable.iter().chain(&self.preview).any(|t| t.major)
    }

    pub fn operation(&self, betas: bool, skip_major: bool) -> Option<RequestedOperation> {
        let targets = if betas { &self.preview } else { &self.stable };
        let mut has_unity_incompatible_latest = false;
        let packages: Vec<_> = targets
            .iter()
            .filter(|t| !skip_major || !t.major)
            .map(|target| {
                has_unity_incompatible_latest |= target.newer_incompatible;
                target.package.clone()
            })
            .collect();
        if packages.is_empty() {
            return None;
        }
        let prerelease_preference = if betas {
            TauriPrereleasePreference::Prerelease
        } else {
            TauriPrereleasePreference::Stable
        };
        Some(if self.selected {
            RequestedOperation::BulkInstalled {
                packages,
                prerelease_preference,
                has_unity_incompatible_latest,
            }
        } else {
            RequestedOperation::UpgradeAll {
                packages,
                prerelease_preference,
                has_unity_incompatible_latest,
            }
        })
    }
}

#[derive(Default)]
pub(crate) struct Review {
    pub plans: Option<Plans>,
    pub betas: bool,
    pub skip_major: bool,
    pub backup: Option<bool>,
    pub selected: usize,
    pub empty: bool,
}

impl ManageScreen {
    pub(crate) fn refresh_catalog(&mut self, cx: &mut Context<ProjectsView>) {
        if self.is_loading() || self.background_loading || self.prerelease_confirm {
            return;
        }
        self.env.packages.clear_cache();
        self.load(cx);
    }

    pub(crate) fn change_package_tab(&mut self, tab: Tab) {
        self.workspace.tab = tab;
        self.reset_package_scroll();
    }

    pub(crate) fn package_list(&mut self) -> ListState {
        self.workspace
            .list
            .get_or_insert_with(|| ListState::new(0, ListAlignment::Top, px(180.)))
            .clone()
    }

    pub fn reset_package_scroll(&mut self) {
        self.anchor = None;
        self.workspace.list = None;
    }

    pub fn toggle_details(&mut self, id: &str) {
        let expanded = &mut self.workspace.expanded;
        if expanded.as_deref() == Some(id) {
            *expanded = None;
        } else {
            *expanded = Some(id.into());
        }
        if let Some(list) = &self.workspace.list {
            list.remeasure();
        }
    }

    pub fn review_scope(&mut self, betas: bool, cx: &mut Context<ProjectsView>) {
        if self.is_loading() {
            return;
        }
        let Some(data) = self.load.data() else { return };
        let results = Results::new(self);
        let scope = Scope::new(self, &results);
        let plans = Plans::new(&scope, data);
        self.workspace.review = Review {
            plans: Some(plans),
            selected: results.selected,
            ..Default::default()
        };
        self.replan(betas, false, cx);
    }

    /// A different set of direct targets needs a fresh resolver transaction.
    /// Only replace a completed preview, never an in-flight operation.
    pub fn replan(&mut self, betas: bool, skip_major: bool, cx: &mut Context<ProjectsView>) {
        if self
            .op
            .as_ref()
            .is_some_and(|op| !matches!(op.phase, OpPhase::Confirming))
        {
            return;
        }
        let state = &mut self.workspace.review;
        let Some(plans) = &state.plans else { return };
        let next = plans.operation(betas, skip_major);
        state.betas = betas;
        state.skip_major = skip_major;
        state.empty = next.is_none();
        self.confirm = None;
        self.op = None;
        if let Some(operation) = next {
            self.request_operation(operation, cx);
        }
        cx.notify();
    }

    pub fn dismiss_review(&mut self, cx: &mut Context<ProjectsView>) {
        if self.missing_dependencies.take().is_some() {
            self.workspace.review_focus = None;
            cx.notify();
        } else if self.confirm.is_some() || self.workspace.review.empty {
            self.op = None;
            self.confirm = None;
            self.workspace.review = Review::default();
            self.workspace.review_focus = None;
            cx.notify();
        } else if self.op.is_some() {
            self.cancel_operation(cx);
        }
    }
}

#[derive(Clone)]
pub(crate) enum FilterChange {
    Repository(String, bool),
    Local(bool),
    Prerelease(bool),
    Reset,
}

impl ManageScreen {
    pub(crate) fn change_filters(&mut self, change: FilterChange, cx: &mut Context<ProjectsView>) {
        use alcom_core::operations::{packages, settings};
        if self.is_loading() {
            return;
        }
        let Some(data) = self.load.data() else { return };
        let repos = &data.repositories;
        let mut sources = Vec::new();
        let mut hide_local = None;
        let mut prerelease = None;
        let reset = matches!(change, FilterChange::Reset);
        match change {
            FilterChange::Repository(id, shown) => sources.push((id, shown)),
            FilterChange::Local(shown) => hide_local = Some(!shown),
            FilterChange::Prerelease(shown) => prerelease = Some(shown),
            FilterChange::Reset => {
                sources.extend(
                    repos
                        .hidden_user_repositories
                        .iter()
                        .map(|id| (id.clone(), true)),
                );
                if repos.hide_local_user_packages {
                    hide_local = Some(false);
                }
                if repos.show_prerelease_packages {
                    prerelease = Some(false);
                }
            }
        }
        let reload = sources.iter().any(|(_, shown)| *shown);
        if reset {
            if let Some(data) = self.load.data_mut() {
                data.repositories.hidden_user_repositories.clear();
                data.repositories.hide_local_user_packages = false;
                data.repositories.show_prerelease_packages = false;
            }
            self.refresh_rows();
        } else {
            for (id, shown) in &sources {
                self.set_repository_shown(Some(id), *shown);
            }
            if let Some(hide) = hide_local {
                self.set_hide_local(hide);
            }
            if let Some(shown) = prerelease {
                self.set_show_prerelease(shown);
            }
        }
        self.reset_package_scroll();
        self.workspace.filter_saving = true;
        let session = self.session.clone();
        let env = self.env.clone();
        let save = env.tokio.spawn(async move {
            for (id, shown) in sources {
                if shown {
                    packages::show_repository(&env.config, &env.packages, id).await?;
                } else {
                    packages::hide_repository(&env.config, id).await?;
                }
            }
            if let Some(hide) = hide_local {
                packages::set_hide_local_user_packages(&env.config, hide).await?;
            }
            if let Some(shown) = prerelease {
                settings::set_show_prerelease_packages(&env.io, &env.settings, shown).await?;
            }
            Ok::<_, alcom_core::error::RustError>(())
        });
        cx.spawn(async move |view, cx| {
            let result = save.await.unwrap_or_else(|e| {
                Err(alcom_core::error::RustError::Unrecoverable {
                    message: e.to_string(),
                })
            });
            let _ = view.update(cx, |view, cx| {
                let Some(m) = view
                    .manage
                    .as_mut()
                    .filter(|m| std::sync::Arc::ptr_eq(&m.session, &session))
                else {
                    return;
                };
                m.workspace.filter_saving = false;
                if reload {
                    m.refetch_packages(cx);
                }
                if let Err(e) = result {
                    m.refetch_repositories(cx);
                    view.push_thrown_error(e, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// Warn only about dependents that will still be installed after the resolved
/// changes. An updated package may no longer require the removed dependency.
pub(super) fn missing_after_removal(
    lang: crate::i18n::Language,
    installed: &std::collections::HashMap<String, alcom_core::dto::TauriBasePackageInfo>,
    changes: &alcom_core::operations::project::TauriPendingProjectChanges,
) -> Vec<String> {
    use alcom_core::operations::project::TauriPackageChange;
    if !changes
        .package_changes
        .iter()
        .any(|(_, change)| matches!(change, TauriPackageChange::Remove(_)))
    {
        return Vec::new();
    }
    let mut removed = HashSet::new();
    let mut after = installed
        .iter()
        .collect::<std::collections::HashMap<_, _>>();
    for (id, change) in &changes.package_changes {
        match change {
            TauriPackageChange::Remove(_) => {
                removed.insert(id);
                after.remove(id);
            }
            TauriPackageChange::InstallNew(pkg) => {
                after.insert(id, pkg);
            }
        }
    }
    let mut warnings = Vec::new();
    for pkg in after.values() {
        for dep in &pkg.vpm_dependencies {
            if removed.contains(dep) {
                let name = pkg.display_name.as_ref().unwrap_or(&pkg.name);
                warnings.push(
                    lang.message(
                        "packages.dependency_remains",
                        crate::i18n::Values::new()
                            .var("name", (name).to_string())
                            .var("dep", (dep).to_string()),
                    ),
                );
            }
        }
    }
    warnings.sort();
    warnings
}
