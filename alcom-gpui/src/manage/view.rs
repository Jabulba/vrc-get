/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The manage screen's state and logic: the four queries' load state, the
//! row fold, the search/selection/bulk algebra, the Unity version list,
//! the migration suggestions and the change flow's state machine. The
//! render lives in [`super::render`].
//!
//! The old UI's source is `vrc-get-gui/app/_main/projects/manage/`:
//! `index.tsx` (page, header, migration cards), `-package-list-card.tsx`
//! (heading, bulk card, table, rows) and `-use-package-change.tsx` (the
//! change flow and its dialogs). The behaviour contracts live in
//! [`super::rows`] and [`super::changes`]; this module is the view state
//! and the wiring, and the operations run through [`crate::background`]'s
//! spawn-task plumbing.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Bounds, Context, Pixels};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use alcom_core::dto::{TauriBasePackageInfo, TauriPackage};
use alcom_core::operations::packages::{TauriRepositoriesInfo, TauriUserPackage};
use alcom_core::operations::project::{
    TauriMigrateVrcUnityVersion, TauriPrereleasePreference, TauriProjectDetails,
};
use alcom_core::operations::settings::TauriUnityVersions;
use alcom_core::state::PackageUpdateListener;
use alcom_core::unity_dependency::MissingUnityDependency;

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, TrackedOperation, spawn_task};
use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::listing::compare_unity_version_string;
use crate::projects_view::ProjectsView;
use crate::thrown_error::ThrownError;
use crate::widgets::toast::ToastKind;

#[cfg(test)]
use super::migration::migration_requests_for;
use super::migration::{
    FindUnityForChange, MigrationFinalizeOutcome, MigrationOutputBuffer, ProjectBackupType,
    confirm_dialog_kind, find_unity_for_unity_change, migration_finalize_toast,
    vrc_migration_target,
};
use super::migration_flow::{MigrationFlow, MigrationPhase, call_unity_for_migration};
use super::standalone::BackupProgress;

use super::changes::{
    BulkUpdateMode, PackageBulkMode, PackageChangeCategory, RequestedOperation, ToastMessage,
    bulk_update_mode_for_package, can_bulk_update, create_changes_command, is_same_latest,
    needs_double_check, toast_for_operation, update_mode_from_package_modes,
};
use super::rows::{
    PackageLatestInfo, PackageRowInfo, VRCSDK_PACKAGES, combine_packages_and_project_details,
};

/// The four queries the old manage page runs on open (`index.tsx`): the
/// repository info, the Unity versions, the project details and the
/// repository package cache.
#[derive(Debug, Clone)]
pub struct ManageData {
    /// `projectDetails(path)`.
    pub details: TauriProjectDetails,
    /// `environmentPackages` (the repository cache).
    pub packages: Vec<TauriPackage>,
    /// `environmentRepositoriesInfo`.
    pub repositories: TauriRepositoriesInfo,
    /// `environmentUnityVersions`.
    pub unity_versions: TauriUnityVersions,
}

/// The load state of the four queries.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum ManageLoad {
    /// Nothing loaded yet.
    NotLoaded,
    /// A load is in flight (the old react-query `isLoading`).
    Loading,
    /// Loaded successfully.
    Loaded(ManageData),
    /// The last load failed.
    Failed(String),
}

impl ManageLoad {
    /// Whether any of the four queries is still loading.
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::NotLoaded | Self::Loading)
    }

    /// The loaded data, when there is any.
    pub fn data(&self) -> Option<&ManageData> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }

    /// The loaded data, mutably.
    pub fn data_mut(&mut self) -> Option<&mut ManageData> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }
}

/// One event the package-cache listener forwards to the screen (the old
/// `package-update-in-progress` / `package-updated` frontend events).
#[derive(Debug)]
pub enum ManagePackagesEvent {
    /// A background refetch started (`true`) or finished (`false`): the
    /// old `usePackageUpdateInProgress` value spinning the refresh button.
    InProgress(bool),
    /// The refetched package list.
    Updated(Vec<TauriPackage>),
}

/// The listener the package cache runs with: it forwards the cache-update
/// events to the screen's channel and persists the refetched repository
/// ids like the old GUI's listener did.
pub struct ManagePackagesListener {
    tx: UnboundedSender<ManagePackagesEvent>,
    settings: Arc<alcom_core::state::SettingsState>,
}

impl ManagePackagesListener {
    /// Creates the listener plus the receiver the screen drains.
    pub fn new(
        settings: Arc<alcom_core::state::SettingsState>,
    ) -> (Arc<Self>, UnboundedReceiver<ManagePackagesEvent>) {
        let (tx, rx) = unbounded_channel();
        (Arc::new(Self { tx, settings }), rx)
    }
}

impl PackageUpdateListener for ManagePackagesListener {
    fn update_in_progress(&self, in_progress: bool) {
        let _ = self.tx.send(ManagePackagesEvent::InProgress(in_progress));
    }

    fn background_updated(&self, packages: Vec<TauriPackage>) {
        let _ = self.tx.send(ManagePackagesEvent::Updated(packages));
    }

    fn persist_repository_ids<'a>(
        &'a self,
        io: &'a vrc_get_vpm::io::DefaultEnvironmentIo,
        collection: &'a vrc_get_vpm::environment::PackageCollection,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        let settings = self.settings.clone();
        Box::pin(async move {
            alcom_core::state::update_repository_ids(&settings, io, collection).await;
        })
    }
}

/// The Unity versions the VRChat SDK supports (the old
/// `VRCSDK_UNITY_VERSIONS` in `vrc-get-gui/lib/constants.ts`).
pub const VRCSDK_UNITY_VERSIONS: [&str; 4] =
    ["2019.4.31f1", "2022.3.6f1", "2022.3.22f1", "6000.0.67f1"];

/// One entry of the Unity version selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnityVersionEntry {
    /// The version string.
    pub name: String,
    /// Whether the VRChat SDK cannot run it (the old unsupported group).
    pub unsupported: bool,
}

/// The install/upgrade split's variants — the old `latestKey`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatestKey {
    /// `stableLatest` — the old `"stable"` preference.
    Stable,
    /// `nonBreakingStableLatest`.
    NonBreaking,
    /// `latest` — the old `"followSettings"` preference.
    Prerelease,
}

impl LatestKey {
    /// The old `prereleasePreference` the variant sends.
    pub fn prerelease_preference(self) -> TauriPrereleasePreference {
        match self {
            Self::Prerelease => TauriPrereleasePreference::FollowSettings,
            Self::Stable | Self::NonBreaking => TauriPrereleasePreference::Stable,
        }
    }

    /// The row's latest-info bucket the variant installs or upgrades to.
    pub fn latest_for(self, row: &PackageRowInfo) -> &PackageLatestInfo {
        match self {
            Self::Stable => &row.stable_latest,
            Self::NonBreaking => &row.non_breaking_stable_latest,
            Self::Prerelease => &row.latest,
        }
    }
}

/// One Unity migration suggestion the page renders (`MigrationCards`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationCard {
    /// `SuggestMajorMigrationCard`: current stream → target stream.
    Major { current: String, target: String },
    /// `SuggestPatchMigrationCard`: patch the recommended stream.
    Patch { major: String },
    /// `SuggestChinaToInternationalMigrationCard`.
    China,
}

/// The pending-change confirm dialog's state.
pub struct ConfirmChanges {
    pub(crate) prerelease: bool,
    pub(crate) missing_after_removal: Vec<String>,
    /// The changes the core built.
    pub changes: alcom_core::operations::project::TauriPendingProjectChanges,
    /// The categorized rows, grouped the way the dialog renders them.
    pub grouped: Vec<(
        PackageChangeCategory,
        Vec<super::changes::PackageChangeDisplay>,
    )>,
    /// Whether the breaking-changes warning shows.
    pub breaking: bool,
    /// Whether the incompatibility warning shows.
    pub incompatible: bool,
    /// The operation the confirm leads to applying.
    pub operation: RequestedOperation,
    /// When the dialog opened (the old `DelayedButton`'s 1000ms gate when
    /// the change set needs a double check).
    pub opened: Instant,
    /// Whether the change set needs the double check at all.
    pub needs_check: bool,
}

/// The old `DelayedButton`'s gate: when the change set needs the double
/// check, Apply accepts clicks one second after the dialog opened.
const APPLY_GATE: Duration = Duration::from_secs(1);

impl ConfirmChanges {
    /// Whether Apply accepts clicks yet.
    pub fn accepts_clicks(&self) -> bool {
        !self.needs_check || self.opened.elapsed() >= APPLY_GATE
    }
}

/// A running operation: the tracked worker plus the phase it is in.
pub struct OpState {
    /// The operation the user requested.
    pub operation: RequestedOperation,
    /// The phase: building the changes, confirming them, or applying.
    pub phase: OpPhase,
    /// The cancel handle (the old GUI's abortable task handle).
    pub token: TrackedOperation,
    /// The progress text the operation announced, if any.
    pub progress: Option<String>,
}

pub enum OpPhase {
    /// `createChanges` is running; its wake task queues the events.
    CreatingChanges(Vec<TaskEvent<String, ChangesOutcome>>),
    /// The confirm dialog is open; Apply starts the apply phase.
    Confirming,
    /// `projectApplyPendingChanges` is running; its wake task queues the
    /// events.
    Applying(Vec<TaskEvent<String, ()>>),
}

/// The core result of the create-changes phase.
pub type ChangesOutcome = alcom_core::operations::project::TauriPendingProjectChanges;

/// One thing the projects view must do after draining the screen: the
/// screen cannot push toasts itself (the stack and the language live on
/// the view).
pub enum ManageEffect {
    /// Raise a toast.
    Toast { kind: ToastKind, title: String },
    /// Re-run the four queries (the old mutation's invalidation).
    Reload,
    /// The dependency check found a missing dependency: open the fix-up
    /// dialog (`MissingUnityDependencyDialog`) above the manage screen —
    /// the old `confirmUnityDependencies` call in `-unity-migration.tsx:129`.
    OpenDependencyDialog {
        unity_path: String,
        unity_version: Option<String>,
        missing: MissingUnityDependency,
    },
}

/// The manage screen's state: everything the four queries, the row fold,
/// the selection and the change flow produce.
pub struct ManageScreen {
    pub(crate) workspace: super::workspace::Workspace,
    // Background work may settle after another project has opened, even at
    // the same path. Route each completion to its original screen only.
    pub(crate) session: Arc<()>,
    /// The project the screen is open on.
    pub project_path: String,
    /// The app environment the operations run against.
    pub env: AppEnv,
    /// The four queries' state.
    pub load: ManageLoad,
    /// The row fold of the loaded data (rebuilt on every load and setting
    /// change; the old `combinePackagesAndProjectDetails`).
    pub rows: Vec<PackageRowInfo>,
    /// The search query filtering the visible rows.
    pub search: String,
    /// The bulk-selected package ids, in selection order.
    pub selected: Vec<String>,
    /// The anchor row's id (the old `lastSelectedPackageIdRef`): the last
    /// clicked row, reset whenever the rows or the search change.
    pub anchor: Option<String>,
    /// Whether the hidden-packages disclosure is expanded.
    pub show_hidden: bool,
    /// The Unity version names, sorted descending like the old selector.
    pub unity_names: Vec<String>,
    /// The Unity version the selector shows (index into `unity_names`).
    pub unity_selected: Option<usize>,
    /// The open Unity-version menu: the trigger's window-space bounds
    /// (finding F4 — the menu anchors below the trigger, not at the
    /// pointer; the trigger's probe cell records them).
    pub unity_menu_below: Option<Bounds<Pixels>>,
    /// The open project menu: the chevron trigger's bounds.
    pub project_menu_below: Option<Bounds<Pixels>>,
    /// The project's saved Unity path, fetched when the project menu
    /// opens (the old `projectGetUnityPath` query): `None` = not fetched
    /// yet, `Some(None)` = fetched with no saved path,
    /// `Some(Some(path))` = a saved path (the forget entry shows).
    pub project_unity_path: Option<Option<String>>,
    /// The open package-filters menu: the trigger's bounds.
    pub filter_menu_below: Option<Bounds<Pixels>>,
    /// The open row context menu: package id + the ellipsis trigger's
    /// bounds.
    pub row_menu: Option<(String, Bounds<Pixels>)>,
    /// The open row version selector: package id + the version trigger's
    /// bounds.
    pub version_menu_below: Option<(String, Bounds<Pixels>)>,
    /// The open upgrade-all split menu: the chevron trigger's bounds.
    pub upgrade_all_menu_below: Option<Bounds<Pixels>>,
    /// The open reinstall-all menu: the ellipsis trigger's bounds.
    pub reinstall_menu_below: Option<Bounds<Pixels>>,
    /// The running operation, if any.
    pub op: Option<OpState>,
    /// The running Unity-version migration, if any (ticket #015): the port
    /// of the old `unityVersionChange`'s resumable flow.
    pub migration: Option<super::migration_flow::MigrationFlow>,
    /// Effects queued by seam handlers (a click that raises a toast without
    /// a flow, e.g. "close Unity before migration"); [`ManageScreen::drain`]
    /// prepends them so the view raises them on the next frame.
    pub pending_effects: Vec<ManageEffect>,
    /// The open confirm dialog.
    pub confirm: Option<ConfirmChanges>,
    /// The open missing-dependencies dialog.
    pub missing_dependencies: Option<Vec<(String, String)>>,
    /// The open show-prerelease confirmation.
    pub prerelease_confirm: bool,
    /// The package-cache refetch in progress (the old background loading).
    pub background_loading: bool,
    /// Whether the four queries are fetching (the old `isLoading`'s
    /// query-fetching half): a manual refresh keeps the loaded data
    /// visible while the queries run.
    pub fetching: bool,
    /// The package-cache listener events queued by the wake task (the
    /// old listener's invalidations, applied on drain).
    pub pending_packages: Vec<ManagePackagesEvent>,
    /// The package-cache listener, created once and shared by every load
    /// and operation (the old GUI's global listener).
    pub packages_listener: Option<Arc<ManagePackagesListener>>,
    // Focus handles and menu handles, grown on demand.
    pub search_fh: Option<gpui::FocusHandle>,
    pub menu_handles: Vec<gpui::FocusHandle>,
    pub version_handles: Vec<gpui::FocusHandle>,
    pub unity_handles: Vec<gpui::FocusHandle>,
    pub filter_handles: Vec<gpui::FocusHandle>,
    pub project_handles: Vec<gpui::FocusHandle>,
    pub row_menu_handles: Vec<gpui::FocusHandle>,
    pub upgrade_all_handles: Vec<gpui::FocusHandle>,
    pub reinstall_handles: Vec<gpui::FocusHandle>,
}

impl ManageScreen {
    /// Creates the screen for `project_path` with nothing loaded yet.
    pub fn new(project_path: String, env: AppEnv) -> Self {
        Self {
            project_path,
            env,
            load: ManageLoad::NotLoaded,
            rows: Vec::new(),
            search: String::new(),
            selected: Vec::new(),
            anchor: None,
            show_hidden: false,
            unity_names: Vec::new(),
            unity_selected: None,
            unity_menu_below: None,
            project_menu_below: None,
            project_unity_path: None,
            filter_menu_below: None,
            row_menu: None,
            version_menu_below: None,
            upgrade_all_menu_below: None,
            reinstall_menu_below: None,
            op: None,
            migration: None,
            pending_effects: Vec::new(),
            confirm: None,
            missing_dependencies: None,
            prerelease_confirm: false,
            background_loading: false,
            fetching: false,
            pending_packages: Vec::new(),
            packages_listener: None,
            workspace: Default::default(),
            session: Arc::new(()),
            search_fh: None,
            menu_handles: Vec::new(),
            version_handles: Vec::new(),
            unity_handles: Vec::new(),
            filter_handles: Vec::new(),
            project_handles: Vec::new(),
            row_menu_handles: Vec::new(),
            upgrade_all_handles: Vec::new(),
            reinstall_handles: Vec::new(),
        }
    }

    /// Installs loaded data and the frozen environment directly, bypassing
    /// the core operations (the parity-capture harness).
    #[cfg(test)]
    pub(crate) fn seed_for_capture(&mut self, data: ManageData, unity_selected: Option<usize>) {
        let project_path = self.project_path.clone();
        let env = self.env.clone();
        *self = Self::new(project_path, env);
        self.unity_names = unity_version_names(&data.unity_versions);
        self.unity_selected = unity_selected;
        self.rebuild_rows(&data);
        self.load = ManageLoad::Loaded(data);
    }

    /// The old `isLoading`: any query fetching, or an operation in flight
    /// (the old `isFetchingMutation` counts the whole operation window —
    /// create-changes, the confirm dialog and the apply — so the
    /// background controls stay inert while one runs; the confirm dialog
    /// blocks them regardless, and `request_operation` refuses a second
    /// operation meanwhile).
    pub fn is_loading(&self) -> bool {
        self.load.is_loading()
            || self.fetching
            || self.workspace.filter_saving
            || self.workspace.review.empty
            || self.op.is_some()
            || self.migration.is_some()
    }

    /// Rebuilds the row fold from the loaded data (the old
    /// `combinePackagesAndProjectDetails` call); like every row change the
    /// old UI made, the selection anchor resets.
    pub fn rebuild_rows(&mut self, data: &ManageData) {
        self.anchor = None;
        self.rows = rows_from_data(data);
    }

    /// The total hidden rows, independent of the search filter: the old
    /// disclosure renders whenever any hidden row exists (its label shows
    /// the filtered count).
    pub fn total_hidden_count(&self) -> usize {
        self.rows.iter().filter(|row| row.is_hidden()).count()
    }

    /// The screen's package-cache listener: created once and shared by
    /// every load and operation (the old GUI's global listener), so a
    /// refetch in flight never loses its receiver to a swap; its events
    /// queue through a wake task onto the screen.
    fn packages_listener(&mut self, cx: &mut Context<ProjectsView>) -> Arc<ManagePackagesListener> {
        if self.packages_listener.is_none() {
            let (listener, rx) = ManagePackagesListener::new(self.env.settings.clone());
            self.packages_listener = Some(listener);
            spawn_wake_task(self.session.clone(), rx, cx, |manage, event| {
                manage.pending_packages.push(event)
            });
        }
        self.packages_listener.clone().expect("created above")
    }

    /// Flips a repository's shown state (the old `setHideRepository`'s
    /// `onMutate`): the optimistic cache update and the row rebuild; the
    /// persistence and its invalidation run in the caller's task.
    pub fn set_repository_shown(&mut self, id: Option<&str>, shown: bool) {
        if let Some(id) = id
            && let Some(data) = self.load.data_mut()
        {
            let hidden = &mut data.repositories.hidden_user_repositories;
            if shown {
                hidden.retain(|hidden| hidden != id);
            } else if !hidden.iter().any(|hidden| hidden == id) {
                hidden.push(id.to_string());
            }
        }
        self.refresh_rows();
    }

    /// The local-packages filter flip (the old `setHideLocalUserPackages`'s
    /// `onMutate`).
    pub fn set_hide_local(&mut self, hide: bool) {
        if let Some(data) = self.load.data_mut() {
            data.repositories.hide_local_user_packages = hide;
        }
        self.refresh_rows();
    }

    /// The prerelease filter flip (the old `setShowPrereleasePackages`'s
    /// `onMutate`).
    pub fn set_show_prerelease(&mut self, shown: bool) {
        if let Some(data) = self.load.data_mut() {
            data.repositories.show_prerelease_packages = shown;
        }
        self.refresh_rows();
    }

    /// Re-runs the row fold from the loaded data; like every row change
    /// the old UI made, the selection anchor resets (the old
    /// `packageRowsData` identity change cleared `lastSelectedPackageIdRef`).
    pub(super) fn refresh_rows(&mut self) {
        if let Some(data) = self.load.data() {
            self.anchor = None;
            self.rows = rows_from_data(data);
        }
    }

    /// The old `onSettled` invalidation: refetch the repositories info and
    /// fold the fresh payload into the rows; a failure reports like any
    /// thrown error.
    pub fn refetch_repositories(&mut self, cx: &mut Context<ProjectsView>) {
        let env = self.env.clone();
        let session = self.session.clone();
        cx.spawn(async move |view, cx| {
            let result = alcom_core::operations::packages::get_repositories_info(
                &env.settings,
                &env.config,
                &env.io,
            )
            .await;
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| match result {
                    Ok(repositories) => {
                        if let Some(manage) = view
                            .manage
                            .as_mut()
                            .filter(|m| Arc::ptr_eq(&m.session, &session))
                        {
                            if let Some(data) = manage.load.data_mut() {
                                data.repositories = repositories;
                            }
                            manage.refresh_rows();
                        }
                        cx.notify();
                    }
                    Err(err) => view.push_thrown_error(err, cx),
                });
            }
        })
        .detach();
    }

    /// The old `environmentPackages` invalidation when a repository
    /// becomes newly shown: refetch the package cache and rebuild the
    /// rows from the fresh payload; a failure reports like any thrown
    /// error.
    pub fn refetch_packages(&mut self, cx: &mut Context<ProjectsView>) {
        let env = self.env.clone();
        let listener = self.packages_listener(cx);
        let session = self.session.clone();
        // The cache starts its refresh worker with tokio::spawn.
        let task = env.tokio.spawn(async move {
            alcom_core::operations::packages::get_packages(
                &env.packages,
                &env.config,
                &env.settings,
                &env.io,
                &env.http,
                listener,
            )
            .await
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.unwrap_or_else(|err| {
                Err(alcom_core::error::RustError::Unrecoverable {
                    message: err.to_string(),
                })
            });
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| match result {
                    Ok(packages) => {
                        if let Some(manage) = view
                            .manage
                            .as_mut()
                            .filter(|m| Arc::ptr_eq(&m.session, &session))
                        {
                            if let Some(data) = manage.load.data_mut() {
                                data.packages = packages;
                            }
                            manage.refresh_rows();
                        }
                        cx.notify();
                    }
                    Err(err) => view.push_thrown_error(err, cx),
                });
            }
        })
        .detach();
    }

    /// The row indices passing the search filter, in row order.
    pub fn filtered_indices(&self) -> Vec<usize> {
        filtered_indices(&self.rows, &self.search)
    }

    /// The row indices the list renders: the filtered, non-hidden rows
    /// (the old list's visible rows; the hidden ones render behind the
    /// disclosure).
    pub fn visible_indices(&self) -> Vec<usize> {
        visible_indices(&self.rows, &self.search)
    }

    /// The filtered hidden rows, in row order (the old hidden-packages
    /// section).
    pub fn hidden_indices(&self) -> Vec<usize> {
        hidden_indices(&self.rows, &self.search)
    }

    /// The filtered hidden rows behind the disclosure.
    pub fn hidden_count(&self) -> usize {
        hidden_count(&self.rows, &self.search)
    }

    /// The bulk mode of the current selection, filtered to rows that still
    /// exist (the old `bulkUpdatePackageIds` filter).
    pub fn bulk_mode(&self) -> BulkUpdateMode {
        bulk_mode_for(&self.rows, &self.selected)
    }

    /// Whether a row's checkbox offers at least one of the selection's bulk
    /// actions (the old `canBulkUpdate`).
    pub fn row_bulk_available(&self, row: &PackageRowInfo) -> bool {
        row_bulk_available(&self.rows, &self.selected, row)
    }

    /// Toggles a row's selection (the old `onBulkUpdateCheckboxClick`):
    /// shift-click extends from the anchor row; every click moves the
    /// anchor to the clicked row.
    pub fn toggle_selection(&mut self, index: usize, shift: bool) {
        if shift
            && let Some(anchor) = self.anchor.clone()
            && shift_range_selection(
                &self.rows,
                &mut self.selected,
                &anchor,
                index,
                &self.search,
                self.show_hidden,
            )
        {
            self.anchor = self.rows.get(index).map(|row| row.id.clone());
            return;
        }
        toggle_selection(&mut self.selected, &self.rows, index);
        self.anchor = self.rows.get(index).map(|row| row.id.clone());
    }

    /// The selection's ids, filtered to existing rows (the old
    /// `bulkUpdatePackageIds`).
    pub fn selected_ids(&self) -> Vec<String> {
        selected_ids(&self.rows, &self.selected)
    }

    /// The upgrade-all actions the heading renders, in the old order.
    pub fn upgrade_all_actions(&self) -> Vec<LatestKey> {
        upgrade_all_actions_for(&self.rows)
    }

    /// The bulk install-split actions of the current selection.
    pub fn bulk_install_actions(&self, mode: &BulkUpdateMode) -> Vec<LatestKey> {
        bulk_install_actions_for(
            mode,
            self.load
                .data()
                .map(|data| data.repositories.show_prerelease_packages)
                .unwrap_or(false),
        )
    }

    /// Whether the project is a VRChat project (any installed VRCSDK
    /// package): the gate the Unity selector's split and the migration
    /// cards use.
    pub fn is_vrc_project(&self) -> bool {
        self.load
            .data()
            .map(|data| is_vrc_project(&data.details))
            .unwrap_or(false)
    }

    /// The Unity version list the selector offers.
    pub fn unity_version_list(&self) -> Vec<UnityVersionEntry> {
        unity_version_list_for(&self.unity_names, self.is_vrc_project())
    }

    /// Starts the four-query load (the old page's four react-query hooks).
    pub fn load(&mut self, cx: &mut Context<ProjectsView>) {
        if !matches!(self.load, ManageLoad::Loaded(_)) {
            self.load = ManageLoad::Loading;
        }
        // The old `isLoading`'s query-fetching half: a refetch keeps the
        // loaded data visible while the four queries run.
        self.fetching = true;
        cx.notify();

        let env = self.env.clone();
        let path = self.project_path.clone();
        let listener = self.packages_listener(cx);
        let session = self.session.clone();
        cx.spawn(async move |view, cx| {
            let AppEnv {
                io,
                settings,
                packages,
                config,
                http,
                tokio,
                ..
            } = env;
            let spawned = tokio.spawn(async move {
                let repositories = alcom_core::operations::packages::get_repositories_info(
                    &settings, &config, &io,
                )
                .await?;
                let unity_versions =
                    alcom_core::operations::settings::get_unity_versions(&io).await?;
                let details =
                    alcom_core::operations::project::get_project_details(path.clone()).await?;
                let packages = alcom_core::operations::packages::get_packages(
                    &packages, &config, &settings, &io, &http, listener,
                )
                .await?;
                let backup_path = settings
                    .load(&io)
                    .await
                    .ok()
                    .and_then(|s| s.project_backup_path().map(str::to_owned))
                    .unwrap_or_else(alcom_core::utils::default_backup_path);
                Ok::<_, alcom_core::error::RustError>((
                    backup_path,
                    ManageData {
                        packages,
                        details,
                        repositories,
                        unity_versions,
                    },
                ))
            });
            // A panic inside the spawned task surfaces as an unrecoverable
            // load failure, like any other thrown error.
            let result = match spawned.await {
                Ok(result) => result,
                Err(err) => Err(alcom_core::error::RustError::Unrecoverable {
                    message: err.to_string(),
                }),
            };
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| {
                    if let Some(manage) = view
                        .manage
                        .as_mut()
                        .filter(|m| Arc::ptr_eq(&m.session, &session))
                    {
                        match result {
                            Ok((backup_path, data)) => {
                                manage.workspace.backup_path = Some(backup_path);
                                manage.unity_names = unity_version_names(&data.unity_versions);
                                manage.rebuild_rows(&data);
                                manage.load = ManageLoad::Loaded(data);
                                manage.fetching = false;
                                if let Some(selected) = manage.workspace.pending_local.take() {
                                    manage.review_local_package(selected, cx);
                                }
                            }
                            Err(err) => {
                                log::error!("manage load failed: {err:?}");
                                manage.load = ManageLoad::Failed(format!("{err:?}"));
                                manage.fetching = false;
                            }
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Fetches the project's saved Unity path — the old
    /// `projectGetUnityPath` query, which the old UI remounts (and
    /// refetches, staleTime 0) whenever the project menu opens. The menu
    /// renders the cached value meanwhile (stale-while-revalidate); a
    /// failed fetch keeps the cache (the old query toasts nothing).
    pub fn refresh_project_unity_path(&mut self, cx: &mut Context<ProjectsView>) {
        let env = self.env.clone();
        let path = self.project_path.clone();
        let session = self.session.clone();
        cx.spawn(async move |view, cx| {
            let _entered = env.tokio.enter();
            let result = alcom_core::operations::project::get_unity_path(&env.io, path).await;
            let Ok(unity_path) = result else {
                return;
            };
            let Some(view) = view.upgrade() else {
                return;
            };
            view.update(cx, |view, cx| {
                if let Some(manage) = view
                    .manage
                    .as_mut()
                    .filter(|m| Arc::ptr_eq(&m.session, &session))
                {
                    manage.project_unity_path = Some(unity_path);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Clears the project's saved Unity path — the old
    /// `setUnityPath.mutate(null)`: the optimistic update hides the menu
    /// entry at once, the core op runs, and the outcome toasts — the
    /// success toast / `toastThrownError`, with the rollback on failure.
    pub fn forget_unity_path(&mut self, language: Language, cx: &mut Context<ProjectsView>) {
        // The old `onMutate`'s optimistic update.
        let previous = self.project_unity_path.take();
        self.project_unity_path = Some(None);
        let env = self.env.clone();
        let path = self.project_path.clone();
        let session = self.session.clone();
        cx.spawn(async move |view, cx| {
            let _entered = env.tokio.enter();
            let result = alcom_core::operations::project::set_unity_path(&env.io, path, None).await;
            let Some(view) = view.upgrade() else {
                return;
            };
            view.update(cx, |view, cx| {
                if view.manage.is_none() {
                    return;
                }
                let toast = match result {
                    Ok(_) => Some((
                        ToastKind::Success,
                        env.locales
                            .t(language, "projects:toast:forgot unity path", &Values::new())
                            .into_owned(),
                    )),
                    Err(err) => {
                        // The old `onError`: console.error, the
                        // thrown-error toast, and the rollback.
                        log::error!("failed to forget the project's Unity path: {err:?}");
                        if let Some(manage) = view
                            .manage
                            .as_mut()
                            .filter(|m| Arc::ptr_eq(&m.session, &session))
                        {
                            manage.project_unity_path = previous;
                        }
                        thrown_error_title(err, &env.locales, language)
                            .map(|title| (ToastKind::Error, title))
                    }
                };
                if let Some((kind, title)) = toast {
                    view.push_toast(kind, title, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Drains the package-cache and operation queues; the wake tasks push
    /// their events onto the screen, the projects view calls this once per
    /// frame while the screen is open and applies the returned effects.
    pub fn drain(
        &mut self,
        locales: &LocaleSet,
        language: Language,
        cx: &mut Context<ProjectsView>,
    ) -> Vec<ManageEffect> {
        let mut effects = Vec::new();

        // Seam-queued effects (a click that raises a toast without a flow,
        // e.g. "close Unity before migration").
        effects.extend(std::mem::take(&mut self.pending_effects));

        for event in std::mem::take(&mut self.pending_packages) {
            match event {
                ManagePackagesEvent::InProgress(in_progress) => {
                    self.background_loading = in_progress;
                }
                ManagePackagesEvent::Updated(packages) => {
                    if let Some(data) = self.load.data_mut() {
                        data.packages = packages;
                    }
                    self.refresh_rows();
                }
            }
        }

        // The Unity-version migration flow (ticket #015), drained
        // independently of the package-change operation.
        if self.migration.is_some() {
            effects.extend(self.drain_migration(locales, language, cx));
        }

        let mut op = self.op.take();
        let Some(active) = op.as_mut() else {
            return effects;
        };
        let mut settled: Option<Settled> = None;
        match &mut active.phase {
            OpPhase::CreatingChanges(queue) => {
                settled = drain_queue(queue, &mut active.progress, Settled::Changes);
            }
            OpPhase::Applying(queue) => {
                settled = drain_queue(queue, &mut active.progress, |_| Settled::Applied);
            }
            OpPhase::Confirming => {}
        }
        match settled {
            None => self.op = op,
            Some(Settled::Changes(changes)) => {
                active.phase = OpPhase::Confirming;
                let operation = active.operation.clone();
                self.op = op;
                self.open_confirm(changes, operation, cx);
            }
            Some(Settled::Applied) => {
                self.workspace.review = Default::default();
                let operation = active.operation.clone();
                after_applied(
                    &mut self.selected,
                    &mut self.anchor,
                    &operation,
                    locales,
                    language,
                    &mut effects,
                );
            }
            Some(Settled::Err(err)) => {
                self.workspace.review = Default::default();
                fail_operation(
                    &mut self.missing_dependencies,
                    &mut self.selected,
                    &mut self.anchor,
                    err,
                    locales,
                    language,
                    &mut effects,
                );
            }
        }
        effects
    }

    /// Opens the confirm dialog for the built changes (the old
    /// `ProjectChangesDialog`). When the changes need the double-check,
    /// the old `DelayedButton`'s 1000ms gate arms: a timer wakes the view
    /// once when it fires, flipping Apply's enabled state.
    pub(crate) fn open_confirm(
        &mut self,
        changes: ChangesOutcome,
        operation: RequestedOperation,
        cx: &mut Context<ProjectsView>,
    ) {
        let installed: HashMap<String, TauriBasePackageInfo> = self
            .load
            .data()
            .map(|data| {
                data.details
                    .installed_packages
                    .iter()
                    .cloned()
                    .collect::<HashMap<String, TauriBasePackageInfo>>()
            })
            .unwrap_or_default();
        let displays: Vec<super::changes::PackageChangeDisplay> = changes
            .package_changes
            .iter()
            .map(|(id, change)| super::changes::categorize_change(id.as_str(), change, &installed))
            .collect();
        let grouped = super::changes::group_changes_for_dialog(displays.clone());
        let breaking = grouped
            .iter()
            .any(|(category, _)| *category == PackageChangeCategory::UpgradeMajor);
        let incompatible = !changes.conflicts.is_empty();
        use alcom_core::operations::project::TauriPackageChange;
        let prerelease = changes.package_changes.iter().any(|(_, change)| {
            matches!(change, TauriPackageChange::InstallNew(p) if !p.version.pre.is_empty())
        });
        let missing_after_removal = super::workspace::missing_after_removal(&installed, &changes);
        let needs_check = prerelease
            || !missing_after_removal.is_empty()
            || needs_double_check(&displays, &changes.conflicts, &changes.skipped_missing);
        self.confirm = Some(ConfirmChanges {
            prerelease,
            missing_after_removal,
            changes,
            grouped,
            breaking,
            incompatible,
            operation,
            opened: Instant::now(),
            needs_check,
        });
        if needs_check {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(APPLY_GATE).await;
                if let Some(strong) = view.upgrade() {
                    cx.update(|app| strong.update(app, |_, cx| cx.notify()));
                }
            })
            .detach();
        }
    }

    /// Cancels the running operation (the old GUI's cancel: abort the
    /// worker and drop the tracked state; the project keeps whatever the
    /// aborted operation left behind). While the confirm dialog is open
    /// there is nothing to abort: cancel closes the dialog and drops the
    /// pending changes, settling the screen back to idle. Either way the
    /// old `onSettled` ran on both paths: the selection and the anchor
    /// clear and the queries invalidate, reloading the screen.
    pub fn cancel_operation(&mut self, cx: &mut Context<ProjectsView>) {
        let confirming = matches!(
            self.op.as_ref().map(|op| &op.phase),
            Some(OpPhase::Confirming)
        );
        let Some(op) = self.op.take() else {
            return;
        };
        if !confirming {
            log::info!("cancelling manage operation");
            op.token.cancel();
        }
        self.confirm = None;
        self.selected.clear();
        self.workspace.review = Default::default();
        self.anchor = None;
        self.load(cx);
    }

    /// Requests an operation: the old `applyChangesMutation`'s first step,
    /// `createChanges`, as a tracked background task.
    pub fn request_operation(
        &mut self,
        operation: RequestedOperation,
        cx: &mut Context<ProjectsView>,
    ) {
        self.request_operation_from(operation, None, cx);
    }

    fn review_local_package(&mut self, selected: TauriUserPackage, cx: &mut Context<ProjectsView>) {
        let pkg = TauriPackage {
            base: selected.package.clone(),
            source: alcom_core::dto::TauriPackageSource::LocalUser,
        };
        let Some(data) = self.load.data() else { return };
        if data.repositories.hide_local_user_packages
            || !super::rows::compatible_with_unity(&pkg.base, data.details.unity)
        {
            self.pending_effects.push(ManageEffect::Toast {
                kind: ToastKind::Error,
                title:
                    "This local package is hidden or incompatible with the project’s Unity version."
                        .into(),
            });
            return;
        }
        self.request_operation_from(
            RequestedOperation::Install {
                pkg,
                has_unity_incompatible_latest: false,
            },
            Some(selected),
            cx,
        );
    }

    fn request_operation_from(
        &mut self,
        operation: RequestedOperation,
        local: Option<TauriUserPackage>,
        cx: &mut Context<ProjectsView>,
    ) {
        if self.op.is_some() {
            // A request never replaces a running operation: the old GUI's
            // confirm dialog blocks the background while open, and its
            // mutation window is a latent race; an orphaned worker would
            // race the changes state.
            return;
        }
        let env = self.env.clone();
        let path = self.project_path.clone();
        let listener = self.packages_listener(cx);
        let cancel = crate::background::CancelToken::new();
        let token_for_cancel = cancel.clone();
        let (tx, op_rx) = unbounded_channel();
        let command = create_changes_command(&operation);
        let future = async move {
            if let Some(selected) = local {
                return alcom_core::operations::project::install_user_package(
                    &env.settings,
                    &env.packages,
                    &env.changes,
                    &env.io,
                    path,
                    selected,
                )
                .await;
            }
            match command {
                super::changes::CreateChangesCommand::InstallPackages {
                    installs,
                    prerelease_preference,
                } => {
                    alcom_core::operations::project::install_packages(
                        &env.settings,
                        &env.packages,
                        &env.changes,
                        &env.io,
                        path,
                        installs,
                        prerelease_preference,
                    )
                    .await
                }
                super::changes::CreateChangesCommand::Resolve => {
                    alcom_core::operations::project::resolve(
                        &env.settings,
                        &env.packages,
                        &env.config,
                        &env.changes,
                        &env.io,
                        &env.http,
                        path,
                        listener,
                    )
                    .await
                }
                super::changes::CreateChangesCommand::ReinstallPackages { package_ids } => {
                    alcom_core::operations::project::reinstall_packages(
                        &env.settings,
                        &env.packages,
                        &env.config,
                        &env.changes,
                        &env.io,
                        &env.http,
                        path,
                        package_ids,
                        listener,
                    )
                    .await
                }
                super::changes::CreateChangesCommand::RemovePackages { names } => {
                    alcom_core::operations::project::remove_packages(&env.changes, path, names)
                        .await
                }
            }
        };
        let token = spawn_task(&env.tokio, &tx, &token_for_cancel, future);
        spawn_wake_task(
            self.session.clone(),
            op_rx,
            cx,
            move |manage: &mut ManageScreen, event: TaskEvent<String, ChangesOutcome>| {
                if !cancel.is_cancelled()
                    && let Some(op) = manage.op.as_mut()
                    && let OpPhase::CreatingChanges(queue) = &mut op.phase
                {
                    queue.push(event);
                }
            },
        );
        self.op = Some(OpState {
            operation,
            phase: OpPhase::CreatingChanges(Vec::new()),
            token,
            progress: None,
        });
        cx.notify();
    }

    /// Applies the confirmed changes (the old `DelayedButton`'s handler):
    /// `projectApplyPendingChanges` as a tracked background task.
    pub fn apply_confirmed(&mut self, cx: &mut Context<ProjectsView>) {
        self.apply_with_backup(false, cx);
    }

    pub(crate) fn apply_with_backup(&mut self, backup: bool, cx: &mut Context<ProjectsView>) {
        if !self
            .confirm
            .as_ref()
            .is_some_and(ConfirmChanges::accepts_clicks)
        {
            return;
        }
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let Some(op) = self.op.as_mut() else {
            return;
        };
        let version = confirm.changes.changes_version;
        let env = self.env.clone();
        let path = self.project_path.clone();
        let cancel = crate::background::CancelToken::new();
        let token_for_cancel = cancel.clone();
        let (tx, rx) = unbounded_channel();
        let progress = tx.clone();
        let future = async move {
            if backup {
                let _ = progress.send(TaskEvent::Progress("Creating backup…".to_string()));
                super::backup::create_backup(&env.settings, &env.config, &env.io, &path, |_| {})
                    .await?;
                let _ = progress.send(TaskEvent::Progress("Applying changes…".to_string()));
            }
            alcom_core::operations::project::apply_pending_changes(
                &env.changes,
                &env.io,
                &env.http,
                path,
                version,
            )
            .await
        };
        op.token = spawn_task(&env.tokio, &tx, &token_for_cancel, future);
        op.phase = OpPhase::Applying(Vec::new());
        spawn_wake_task(
            self.session.clone(),
            rx,
            cx,
            move |manage: &mut ManageScreen, event: TaskEvent<String, ()>| {
                if !cancel.is_cancelled()
                    && let Some(op) = manage.op.as_mut()
                    && let OpPhase::Applying(queue) = &mut op.phase
                {
                    queue.push(event);
                }
            },
        );
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Unity-version migration flow (ticket #015)
    // -----------------------------------------------------------------

    /// Starts a Unity-version migration — the old `unityVersionChange`. The
    /// seam (a migration card's button or the version menu) passes the
    /// target version and the China-variant allowance. Refuses while an
    /// operation or another migration runs, and while Unity is launching the
    /// project (the old "close unity before migration" toast).
    pub fn start_migration(
        &mut self,
        target_version: String,
        may_use_china_variant: bool,
        language: Language,
        cx: &mut Context<ProjectsView>,
    ) {
        if self.op.is_some() || self.migration.is_some() {
            return;
        }
        // The old flow refuses while Unity is running or launching the
        // project (`projectIsUnityLaunching`: the lockfile OR the opening mark).
        if crate::projects::unity::is_unity_running(std::path::Path::new(&self.project_path))
            || self
                .env
                .unity_state
                .is_opening(std::path::Path::new(&self.project_path))
        {
            self.pending_effects.push(ManageEffect::Toast {
                kind: ToastKind::Error,
                title: self
                    .env
                    .locales
                    .t(
                        language,
                        "projects:toast:close unity before migration",
                        &Values::new(),
                    )
                    .into_owned(),
            });
            return;
        }
        let Some(data) = self.load.data() else {
            return;
        };
        let current_version = data.details.unity_str.clone();
        let is_vrc = is_vrc_project(&data.details);
        let unity_versions = &data.unity_versions;
        self.migration = Some(MigrationFlow::new(
            target_version,
            current_version,
            may_use_china_variant,
            is_vrc,
            unity_versions,
            self.project_path.clone(),
        ));
        cx.notify();
    }

    /// Drains the migration flow's current phase and transitions between the
    /// old `unityVersionChange`'s steps. The dialog phases await the user
    /// (the seam handlers below drive them); the async phases drain their
    /// queue and advance. Returns the effects the view applies.
    pub fn drain_migration(
        &mut self,
        locales: &LocaleSet,
        language: Language,
        cx: &mut Context<ProjectsView>,
    ) -> Vec<ManageEffect> {
        let mut effects = Vec::new();
        let Some(mut flow) = self.migration.take() else {
            return effects;
        };

        // What the drained phase settled on (if anything).
        enum Step {
            Stay,
            Deps(Option<MissingUnityDependency>),
            Copied(String),
            BackedUp,
            Migrated,
            Unity(MigrationFinalizeOutcome),
            Failed(alcom_core::error::RustError),
        }
        let step = match &mut flow.phase {
            MigrationPhase::UnityNotFound { .. }
            | MigrationPhase::ConfirmBackup { .. }
            | MigrationPhase::SelectUnity { .. }
            | MigrationPhase::DependencyDialog => Step::Stay,
            MigrationPhase::ConfirmDeps { queue } => match drain_migration_queue(queue) {
                Some(MigrationSettled::Done(missing)) => Step::Deps(missing),
                Some(MigrationSettled::Err(err)) => Step::Failed(err),
                None => Step::Stay,
            },
            MigrationPhase::Copying { queue, progress } => {
                match drain_archive_queue(queue, progress) {
                    Some(MigrationSettled::Done(new_path)) => Step::Copied(new_path),
                    Some(MigrationSettled::Err(err)) => Step::Failed(err),
                    None => Step::Stay,
                }
            }
            MigrationPhase::BackingUp { queue, progress } => {
                match drain_archive_queue(queue, progress) {
                    Some(MigrationSettled::Done(_archive)) => Step::BackedUp,
                    Some(MigrationSettled::Err(err)) => Step::Failed(err),
                    None => Step::Stay,
                }
            }
            MigrationPhase::Migrating { queue } => match drain_migration_queue(queue) {
                Some(MigrationSettled::Done(())) => Step::Migrated,
                Some(MigrationSettled::Err(err)) => Step::Failed(err),
                None => Step::Stay,
            },
            MigrationPhase::CallingUnity { output, queue } => {
                // Output lines stream into the retained buffer; only the
                // finalize outcome settles the phase.
                let mut settled = None;
                for event in std::mem::take(queue) {
                    match event {
                        TaskEvent::Started => {}
                        TaskEvent::Progress(line) => {
                            output.push(&line);
                        }
                        TaskEvent::Finished(result) => {
                            settled = Some(result);
                            break;
                        }
                    }
                }
                match settled {
                    Some(Ok(outcome)) => Step::Unity(outcome),
                    Some(Err(err)) => Step::Failed(err),
                    None => Step::Stay,
                }
            }
        };

        // Put the (possibly progressed) flow back before transitioning.
        self.migration = Some(flow);

        match step {
            Step::Stay => {}
            Step::Failed(err) => {
                // The old `catch` → `toastThrownError`; the flow aborts and
                // the queries invalidate (neither rolls anything back).
                self.migration = None;
                if let Some(title) = thrown_error_title(err, locales, language) {
                    effects.push(ManageEffect::Toast {
                        kind: ToastKind::Error,
                        title,
                    });
                }
                effects.push(ManageEffect::Reload);
            }
            Step::Deps(None) => self.advance_after_deps(cx),
            Step::Deps(Some(missing)) => {
                // The old `confirmUnityDependencies` call
                // (`-unity-migration.tsx:129`): the fix-up dialog is a
                // projects-view dialog; the flow waits behind it.
                if let Some(flow) = self.migration.as_mut() {
                    flow.phase = MigrationPhase::DependencyDialog;
                    effects.push(ManageEffect::OpenDependencyDialog {
                        unity_path: flow.unity_path.clone().unwrap_or_default(),
                        unity_version: flow.unity_version.clone(),
                        missing,
                    });
                }
            }
            Step::Copied(new_path) => {
                if let Some(flow) = self.migration.as_mut() {
                    flow.migrate_project_path = new_path;
                }
                self.advance_after_prep(cx);
            }
            Step::BackedUp => self.advance_after_prep(cx),
            Step::Migrated => self.advance_to_calling_unity(cx),
            Step::Unity(outcome) => {
                let taken = self.migration.take().expect("flow present");
                let target = taken.target_version.clone();
                let (is_error, key, unity_major) = migration_finalize_toast(&outcome, &target);
                let title = match unity_major {
                    Some(major) => locales
                        .t(language, key, &Values::new().var("unityMajor", major))
                        .into_owned(),
                    None => locales.t(language, key, &Values::new()).into_owned(),
                };
                effects.push(ManageEffect::Toast {
                    kind: if is_error {
                        ToastKind::Error
                    } else {
                        ToastKind::Success
                    },
                    title,
                });
                // The old `navigate(manage, newPath)` for the copy case is the
                // projects view's; the reload reflects the settled state.
                effects.push(ManageEffect::Reload);
            }
        }
        effects
    }

    /// Cancels the running migration (the old cancel button): aborts the
    /// in-flight step and clears the flow. Neither rolls anything back — the
    /// project keeps whatever state the completed steps left (the AC's
    /// "same recoverable state"); the reload reflects it.
    pub fn cancel_migration(&mut self, cx: &mut Context<ProjectsView>) {
        if let Some(flow) = self.migration.take()
            && let Some(operation) = &flow.operation
        {
            operation.cancel();
        }
        self.pending_effects.push(ManageEffect::Reload);
        cx.notify();
    }

    /// The backup-type dialog's choice (`MigrationPhase::ConfirmBackup`):
    /// records it, then — a single matching installation is used directly,
    /// several open the Unity selector.
    pub fn migration_choose_backup_type(
        &mut self,
        backup_type: ProjectBackupType,
        cx: &mut Context<ProjectsView>,
    ) {
        let Some(mut flow) = self.migration.take() else {
            return;
        };
        flow.backup_type = Some(backup_type);
        let installations = match &flow.found {
            FindUnityForChange::Found { installations } => installations.clone(),
            FindUnityForChange::NotFound { .. } => Vec::new(),
        };
        if installations.len() == 1 {
            flow.unity_path = Some(installations[0].0.clone());
            flow.unity_version = Some(installations[0].1.clone());
            flow.phase = MigrationPhase::ConfirmDeps { queue: Vec::new() };
            self.migration = Some(flow);
            self.spawn_deps(cx);
        } else {
            flow.phase = MigrationPhase::SelectUnity { installations };
            self.migration = Some(flow);
        }
        cx.notify();
    }

    /// The Unity selector's choice (`MigrationPhase::SelectUnity`): records
    /// the installation and runs the dependency check.
    pub fn migration_select_unity(&mut self, index: usize, cx: &mut Context<ProjectsView>) {
        let Some(mut flow) = self.migration.take() else {
            return;
        };
        let installations = match &flow.phase {
            MigrationPhase::SelectUnity { installations } => installations.clone(),
            _ => Vec::new(),
        };
        let Some(installation) = installations.get(index) else {
            self.migration = Some(flow);
            return;
        };
        flow.unity_path = Some(installation.0.clone());
        flow.unity_version = Some(installation.1.clone());
        flow.phase = MigrationPhase::ConfirmDeps { queue: Vec::new() };
        self.migration = Some(flow);
        self.spawn_deps(cx);
        cx.notify();
    }

    /// The Unity-not-found dialog's re-check — the old `useRecheckUnity`:
    /// refreshes the installed-version list from Unity Hub, refetches and
    /// re-searches; a found version continues the flow, a miss keeps the
    /// dialog open with the warning.
    pub fn migration_retry_find_unity(&mut self, cx: &mut Context<ProjectsView>) {
        // Only the not-found dialog; a running re-check ignores the click
        // (the old button's `disabled={rechecking}`).
        let Some(flow) = self.migration.as_mut() else {
            return;
        };
        let MigrationPhase::UnityNotFound {
            rechecking,
            not_found,
            ..
        } = &mut flow.phase
        else {
            return;
        };
        if *rechecking {
            return;
        }
        *rechecking = true;
        // The old `onMutate: () => setNotFound(false)`.
        *not_found = false;
        let target_version = flow.target_version.clone();
        let may_use_china_variant = flow.may_use_china_variant;
        cx.notify();

        let env = self.env.clone();
        cx.spawn(async move |view, cx| {
            let _entered = env.tokio.enter();
            // The old `useRecheckUnity`'s steps: first the hub refresh —
            // its outcome ignored, its rejection surfaced via
            // `toastThrownError` — then the version-list refetch.
            let versions: Result<_, alcom_core::error::RustError> = match env
                .unity_hub_update
                .update(&env.settings, &env.config, &env.io)
                .await
            {
                Ok(_) => alcom_core::operations::settings::get_unity_versions(&env.io).await,
                Err(err) => Err(err.into()),
            };
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    // The flow may have been cancelled while the re-check
                    // ran (the old dialog is gone then).
                    let Some(manage) = view.manage.as_mut() else {
                        return;
                    };
                    let Some(mut flow) = manage.migration.take() else {
                        return;
                    };
                    match versions {
                        Err(err) => {
                            // The old `onError`: toast, the dialog stays.
                            if let MigrationPhase::UnityNotFound { rechecking, .. } =
                                &mut flow.phase
                            {
                                *rechecking = false;
                            }
                            manage.migration = Some(flow);
                            view.push_thrown_error(err, cx);
                        }
                        Ok(versions) => {
                            let found = find_unity_for_unity_change(
                                &versions,
                                &target_version,
                                may_use_china_variant,
                            );
                            match found {
                                FindUnityForChange::Found { .. } => {
                                    // The old `dialog.close(result)`: the
                                    // flow continues at the backup-type
                                    // dialog.
                                    let dialog_kind = confirm_dialog_kind(&flow.data);
                                    flow.found = found;
                                    flow.phase = MigrationPhase::ConfirmBackup { dialog_kind };
                                    manage.migration = Some(flow);
                                }
                                FindUnityForChange::NotFound { .. } => {
                                    // The old `setNotFound(true)`: the
                                    // dialog stays with the warning; the
                                    // install link is untouched.
                                    if let MigrationPhase::UnityNotFound {
                                        rechecking,
                                        not_found,
                                        ..
                                    } = &mut flow.phase
                                    {
                                        *rechecking = false;
                                        *not_found = true;
                                    }
                                    manage.migration = Some(flow);
                                }
                            }
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// After the dependency check passes, the backup-type switch: copy and
    /// backup-archive run their prep step; migrate-in-place advances at
    /// once. The dependency dialog's continue resumes here from the
    /// projects view.
    pub(crate) fn advance_after_deps(&mut self, cx: &mut Context<ProjectsView>) {
        let backup_type = self.migration.as_ref().and_then(|flow| flow.backup_type);
        match backup_type {
            Some(ProjectBackupType::Copy) => {
                if let Some(flow) = self.migration.as_mut() {
                    flow.phase = MigrationPhase::Copying {
                        queue: Vec::new(),
                        progress: BackupProgress::initial(),
                    };
                }
                self.spawn_copy(cx);
            }
            Some(ProjectBackupType::BackupArchive) => {
                if let Some(flow) = self.migration.as_mut() {
                    flow.phase = MigrationPhase::BackingUp {
                        queue: Vec::new(),
                        progress: BackupProgress::initial(),
                    };
                }
                self.spawn_backup(cx);
            }
            _ => self.advance_after_prep(cx),
        }
        cx.notify();
    }

    /// After the prep (copy or backup, or none): the VRChat SDK migration
    /// runs when [`vrc_migration_target`] is `Some`, otherwise Unity is
    /// called straight away.
    fn advance_after_prep(&mut self, cx: &mut Context<ProjectsView>) {
        let vrc_target = self
            .migration
            .as_ref()
            .and_then(|flow| vrc_migration_target(&flow.data, &flow.target_version));
        if let Some(version) = vrc_target {
            if let Some(flow) = self.migration.as_mut() {
                flow.phase = MigrationPhase::Migrating { queue: Vec::new() };
            }
            self.spawn_migrating(version, cx);
        } else {
            self.advance_to_calling_unity(cx);
        }
        cx.notify();
    }

    /// Opens the Unity-invocation phase (its output streams line by line).
    fn advance_to_calling_unity(&mut self, cx: &mut Context<ProjectsView>) {
        if let Some(flow) = self.migration.as_mut() {
            flow.phase = MigrationPhase::CallingUnity {
                output: MigrationOutputBuffer::default(),
                queue: Vec::new(),
            };
        }
        self.spawn_calling_unity(cx);
        cx.notify();
    }

    /// Spawns one migration step on the shared background plumbing: the
    /// flow guard, the environment and channel setup, the tracked
    /// operation and the wake task are the invariants every step shares;
    /// the step's future ([`build`] — cloning what it needs off the flow
    /// and the environment) and its queue-push closure ([`wake`] —
    /// routing the step's events onto the phase's queue) are the per-step
    /// parts. Generic over the progress payload and the result type: the
    /// archive steps (copy, backup) announce [`BackupProgress`] snapshots
    /// on their queues, the rest plain text.
    fn spawn_step<P, R, F, B>(
        &mut self,
        cx: &mut Context<ProjectsView>,
        build: B,
        wake: impl Fn(&mut ManageScreen, TaskEvent<P, R>) + Send + Sync + 'static,
    ) where
        P: Send + 'static,
        R: Send + 'static,
        B: FnOnce(&mut MigrationFlow, AppEnv, UnboundedSender<TaskEvent<P, R>>) -> F,
        F: Future<Output = Result<R, alcom_core::error::RustError>> + Send + 'static,
    {
        let Some(flow) = self.migration.as_mut() else {
            return;
        };
        let env = self.env.clone();
        // The handle clone must precede the move into the step's future.
        let tokio = env.tokio.clone();
        let cancel = CancelToken::new();
        let (tx, rx) = unbounded_channel();
        // The future owns a sender clone for its progress events; the
        // helper keeps `tx` for the tracked operation's announcements.
        let future = build(flow, env, tx.clone());
        flow.operation = Some(spawn_task(&tokio, &tx, &cancel, future));
        spawn_wake_task(self.session.clone(), rx, cx, wake);
    }

    /// Spawns the dependency check (`confirmUnityDependencies`) in batch
    /// mode — the old `{ batchMode: true }` argument in
    /// `-unity-migration.tsx`; the migration runs Unity with `-batchmode`
    /// (core `rosetta_check_skippable` explains what that voids). A found
    /// missing dependency transitions to `DependencyDialog`, whose
    /// continue resumes at [`Self::advance_after_deps`].
    fn spawn_deps(&mut self, cx: &mut Context<ProjectsView>) {
        self.spawn_step(
            cx,
            |flow, env, _tx| {
                let unity_path = flow.unity_path.clone().unwrap_or_default();
                let unity_version = flow.unity_version.clone();
                async move {
                    Ok(crate::projects::unity::check_dependencies(
                        &env,
                        &unity_path,
                        unity_version.as_deref(),
                        // `{ batchMode: true }` — `-unity-migration.tsx`.
                        true,
                    )
                    .await)
                }
            },
            |manage: &mut ManageScreen,
             event: TaskEvent<String, Option<MissingUnityDependency>>| {
                if let Some(flow) = manage.migration.as_mut()
                    && let MigrationPhase::ConfirmDeps { queue } = &mut flow.phase
                {
                    queue.push(event);
                }
            },
        );
    }

    /// Spawns the copy-to-`-Migrated` step (`copyProject`), streaming its
    /// progress onto the queue as archive snapshots (the old
    /// `MigrationCopyingDialog`'s progress state).
    fn spawn_copy(&mut self, cx: &mut Context<ProjectsView>) {
        self.spawn_step(
            cx,
            |flow, env, tx_progress| {
                let source_path = flow.migrate_project_path.clone();
                async move {
                    super::standalone::run_migration_copy(
                        &env.settings,
                        &env.io,
                        &source_path,
                        tx_progress,
                    )
                    .await
                }
            },
            |manage: &mut ManageScreen, event: TaskEvent<BackupProgress, String>| {
                if let Some(flow) = manage.migration.as_mut()
                    && let MigrationPhase::Copying { queue, .. } = &mut flow.phase
                {
                    queue.push(event);
                }
            },
        );
    }

    /// Spawns the backup step — reusing the standalone backup's production
    /// run (`project_create_backup`), whose progress snapshots land on the
    /// queue as the old `BackupProjectDialog`'s progress state.
    fn spawn_backup(&mut self, cx: &mut Context<ProjectsView>) {
        self.spawn_step(
            cx,
            |flow, env, tx| {
                let project_path = flow.project_path.clone();
                async move {
                    super::standalone::run_standalone_backup(
                        &env.settings,
                        &env.config,
                        &env.io,
                        &project_path,
                        &tx,
                    )
                    .await
                }
            },
            |manage: &mut ManageScreen, event: TaskEvent<BackupProgress, String>| {
                if let Some(flow) = manage.migration.as_mut()
                    && let MigrationPhase::BackingUp { queue, .. } = &mut flow.phase
                {
                    queue.push(event);
                }
            },
        );
    }

    /// Spawns the VRChat SDK migration step (`projectMigrateVrcUnity`).
    fn spawn_migrating(
        &mut self,
        version: TauriMigrateVrcUnityVersion,
        cx: &mut Context<ProjectsView>,
    ) {
        // The listener needs the screen itself: fetch it before the
        // helper re-borrows the flow.
        let listener = self.packages_listener(cx);
        self.spawn_step(
            cx,
            move |flow, env, _tx| {
                let project_path = flow.migrate_project_path.clone();
                async move {
                    alcom_core::operations::project::migrate_vrc_unity(
                        &env.settings,
                        &env.packages,
                        &env.config,
                        &env.io,
                        &env.http,
                        project_path,
                        version,
                        listener,
                    )
                    .await
                }
            },
            |manage: &mut ManageScreen, event: TaskEvent<String, ()>| {
                if let Some(flow) = manage.migration.as_mut()
                    && let MigrationPhase::Migrating { queue } = &mut flow.phase
                {
                    queue.push(event);
                }
            },
        );
    }

    /// Spawns the Unity invocation (`project_call_unity_for_migration`); its
    /// output lines stream as progress onto the queue.
    fn spawn_calling_unity(&mut self, cx: &mut Context<ProjectsView>) {
        self.spawn_step(
            cx,
            |flow, env, tx_output| {
                let project_path = flow.migrate_project_path.clone();
                let unity_path = flow.unity_path.clone().unwrap_or_default();
                async move {
                    let config = env.config.get();
                    call_unity_for_migration(&config, &project_path, &unity_path, &tx_output).await
                }
            },
            |manage: &mut ManageScreen, event: TaskEvent<String, MigrationFinalizeOutcome>| {
                if let Some(flow) = manage.migration.as_mut()
                    && let MigrationPhase::CallingUnity { queue, .. } = &mut flow.phase
                {
                    queue.push(event);
                }
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Pure logic (unit-tested below)
// ---------------------------------------------------------------------------

/// The row indices passing the search filter (the old
/// `filteredPackageIds`: display name, id and keywords, case
/// insensitive; the old query is NOT trimmed — it is lowercased as-is).
pub fn filtered_indices(rows: &[PackageRowInfo], search: &str) -> Vec<usize> {
    let query = search.to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            query.is_empty()
                || row.display_name.to_lowercase().contains(&query)
                || row.id.to_lowercase().contains(&query)
                || row
                    .keywords
                    .iter()
                    .any(|keyword| keyword.to_lowercase().contains(&query))
        })
        .map(|(index, _)| index)
        .collect()
}

/// The row indices the list renders: the filtered, non-hidden rows (the
/// old list's visible rows; the hidden ones render behind the
/// disclosure).
pub fn visible_indices(rows: &[PackageRowInfo], search: &str) -> Vec<usize> {
    filtered_indices(rows, search)
        .into_iter()
        .filter(|index| rows[*index].is_listed())
        .collect()
}

/// The filtered hidden rows, in row order (the old hidden-packages
/// section behind the disclosure).
pub fn hidden_indices(rows: &[PackageRowInfo], search: &str) -> Vec<usize> {
    filtered_indices(rows, search)
        .into_iter()
        .filter(|index| rows[*index].is_hidden())
        .collect()
}

/// The filtered rows behind the hidden-packages disclosure.
pub fn hidden_count(rows: &[PackageRowInfo], search: &str) -> usize {
    filtered_indices(rows, search)
        .iter()
        .filter(|index| rows[**index].is_hidden())
        .count()
}

/// The bulk mode of `selected` over `rows`, filtered to existing rows.
pub fn bulk_mode_for(rows: &[PackageRowInfo], selected: &[String]) -> BulkUpdateMode {
    let modes: Vec<PackageBulkMode> = selected
        .iter()
        .filter_map(|id| rows.iter().find(|row| &row.id == id))
        .map(bulk_update_mode_for_package)
        .collect();
    update_mode_from_package_modes(&modes)
}

/// Whether a row's checkbox offers at least one of the selection's bulk
/// actions (the old `canBulkUpdate`).
pub fn row_bulk_available(
    rows: &[PackageRowInfo],
    selected: &[String],
    row: &PackageRowInfo,
) -> bool {
    if selected.iter().any(|id| id == &row.id) {
        return true;
    }
    can_bulk_update(
        &bulk_mode_for(rows, selected),
        &bulk_update_mode_for_package(row),
    )
}

/// Toggles a row's selection in `selected` (the old checkbox click).
pub fn toggle_selection(selected: &mut Vec<String>, rows: &[PackageRowInfo], index: usize) {
    let Some(id) = rows.get(index).map(|row| row.id.clone()) else {
        return;
    };
    if let Some(position) = selected.iter().position(|selected| *selected == id) {
        selected.remove(position);
    } else {
        selected.push(id);
    }
}

/// The shift-click range (the old `onBulkUpdateCheckboxClick`'s shift
/// branch): checks or unchecks every bulk-updatable row between the
/// anchor and the target in the rendered order (the filtered listed
/// rows, then the expanded hidden rows). The mode comes from the
/// selection BEFORE this click, like the old `prev`. Returns whether the
/// range applied — a missing anchor or target falls back to the plain
/// toggle.
pub fn shift_range_selection(
    rows: &[PackageRowInfo],
    selected: &mut Vec<String>,
    anchor: &str,
    target: usize,
    search: &str,
    show_hidden: bool,
) -> bool {
    let filtered = filtered_indices(rows, search);
    let mut ordered: Vec<usize> = filtered
        .iter()
        .copied()
        .filter(|index| rows[*index].is_listed())
        .collect();
    if show_hidden {
        ordered.extend(
            filtered
                .iter()
                .copied()
                .filter(|index| rows[*index].is_hidden()),
        );
    }
    let Some(anchor_position) = ordered.iter().position(|index| rows[*index].id == anchor) else {
        return false;
    };
    let Some(target_position) = ordered.iter().position(|index| *index == target) else {
        return false;
    };
    let (start, end) = if anchor_position < target_position {
        (anchor_position, target_position)
    } else {
        (target_position, anchor_position)
    };
    let target_id = rows[target].id.clone();
    let next_checked = !selected.contains(&target_id);
    // The old mode comes from the selection BEFORE this click.
    let mode = bulk_mode_for(rows, selected);
    for index in &ordered[start..=end] {
        let row = &rows[*index];
        if !can_bulk_update(&mode, &bulk_update_mode_for_package(row)) {
            continue;
        }
        if next_checked {
            if !selected.contains(&row.id) {
                selected.push(row.id.clone());
            }
        } else {
            selected.retain(|id| *id != row.id);
        }
    }
    true
}

/// The selection's ids, filtered to existing rows (the old
/// `bulkUpdatePackageIds`).
pub fn selected_ids(rows: &[PackageRowInfo], selected: &[String]) -> Vec<String> {
    selected
        .iter()
        .filter(|id| rows.iter().any(|row| row.id == **id))
        .cloned()
        .collect()
}

/// The old `toastThrownError`'s title for a failed flow: the error's
/// localizable message or raw text; `None` when the error is skipped
/// (Unrecoverable — the old toast throws silently). The view-level
/// `ProjectsView::push_thrown_error` keeps the rich runs; these flows
/// carry plain titles through `ManageEffect::Toast` / direct pushes.
fn thrown_error_title(
    err: alcom_core::error::RustError,
    locales: &LocaleSet,
    language: Language,
) -> Option<String> {
    match ThrownError::of(err) {
        ThrownError::Skipped => None,
        ThrownError::Localizable { id, values } => {
            Some(locales.t(language, &id, &values).into_owned())
        }
        ThrownError::Raw(message) => Some(message),
    }
}

/// The settle outcome of an operation task: its changes built, applied,
/// or failed.
enum Settled {
    Changes(ChangesOutcome),
    Applied,
    Err(alcom_core::error::RustError),
}

/// Drains a phase's queued task events into `progress`, returning the
/// settle outcome when the task finished.
fn drain_queue<R>(
    queue: &mut Vec<TaskEvent<String, R>>,
    progress: &mut Option<String>,
    on_success: impl FnOnce(R) -> Settled,
) -> Option<Settled> {
    for event in std::mem::take(queue) {
        match event {
            TaskEvent::Started => {}
            TaskEvent::Progress(text) => *progress = Some(text),
            TaskEvent::Finished(Ok(value)) => return Some(on_success(value)),
            TaskEvent::Finished(Err(err)) => return Some(Settled::Err(err)),
        }
    }
    None
}

/// The result of a migration step's queue drain.
enum MigrationSettled<R> {
    /// The step finished successfully with this value.
    Done(R),
    /// The step finished with a localizable error.
    Err(alcom_core::error::RustError),
}

/// Drains one migration step's event queue (the migration analogue of
/// [`drain_queue`]): progress events are dropped — the steps that render
/// progress drain through [`drain_archive_queue`] — and the settle
/// outcome is returned once the task finished.
fn drain_migration_queue<R>(queue: &mut Vec<TaskEvent<String, R>>) -> Option<MigrationSettled<R>> {
    for event in std::mem::take(queue) {
        match event {
            TaskEvent::Started | TaskEvent::Progress(_) => {}
            TaskEvent::Finished(Ok(value)) => return Some(MigrationSettled::Done(value)),
            TaskEvent::Finished(Err(err)) => return Some(MigrationSettled::Err(err)),
        }
    }
    None
}

/// Drains one archive step's (copy / backup) event queue: each progress
/// snapshot adopts onto the dialog's state by the old dialog's rule — a
/// behind snapshot never replaces a newer one — and the settle outcome is
/// returned once the task finished.
fn drain_archive_queue<R>(
    queue: &mut Vec<TaskEvent<BackupProgress, R>>,
    progress: &mut BackupProgress,
) -> Option<MigrationSettled<R>> {
    for event in std::mem::take(queue) {
        match event {
            TaskEvent::Started => {}
            TaskEvent::Progress(snapshot) => progress.adopt(snapshot),
            TaskEvent::Finished(Ok(value)) => return Some(MigrationSettled::Done(value)),
            TaskEvent::Finished(Err(err)) => return Some(MigrationSettled::Err(err)),
        }
    }
    None
}

/// Spawns the wake task for one manage event channel: every event lands
/// in the screen's queue and wakes the view, so the next drain sees it —
/// the manage-screen analogue of [`ProjectsView::start_listener_drain`].
/// GPUI re-renders only notified entities; without the wake a finished
/// task would sit unseen until an unrelated interaction.
fn spawn_wake_task<T: Send + 'static>(
    session: Arc<()>,
    mut rx: UnboundedReceiver<T>,
    cx: &mut Context<ProjectsView>,
    queue: impl Fn(&mut ManageScreen, T) + Send + Sync + 'static,
) {
    cx.spawn(async move |view, cx| {
        while let Some(event) = rx.recv().await {
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    if let Some(manage) = view
                        .manage
                        .as_mut()
                        .filter(|m| Arc::ptr_eq(&m.session, &session))
                    {
                        queue(manage, event);
                    }
                    cx.notify();
                })
            });
        }
    })
    .detach();
}

/// The row fold of `data` (the old `combinePackagesAndProjectDetails`
/// call): the package cache combined with the project's details.
fn rows_from_data(data: &ManageData) -> Vec<PackageRowInfo> {
    combine_packages_and_project_details(
        &data.packages,
        Some(&data.details),
        &data.repositories.hidden_user_repositories,
        data.repositories.hide_local_user_packages,
        &data.repositories.user_repositories,
        data.repositories.show_prerelease_packages,
    )
}

/// The upgrade-all actions the heading renders (the old
/// `onUpgradeAllRequest`'s availability rules), in the old order.
pub fn upgrade_all_actions_for(rows: &[PackageRowInfo]) -> Vec<LatestKey> {
    let mut actions = Vec::new();
    let upgradable_to_stable = rows
        .iter()
        .any(|row| matches!(row.stable_latest, PackageLatestInfo::Upgradable { .. }));
    let upgradable_to_non_breaking = rows.iter().any(|row| {
        matches!(
            row.non_breaking_stable_latest,
            PackageLatestInfo::Upgradable { .. }
        )
    }) && rows
        .iter()
        .any(|row| !is_same_latest(&row.stable_latest, &row.non_breaking_stable_latest));
    let upgrading_to_prerelease = rows.iter().any(|row| {
        matches!(row.latest, PackageLatestInfo::Upgradable { .. })
            && row
                .latest
                .pkg()
                .map(|pkg| !pkg.base.version.pre.is_empty())
                .unwrap_or(false)
    });
    if upgradable_to_stable {
        actions.push(LatestKey::Stable);
    }
    if upgradable_to_non_breaking {
        actions.push(LatestKey::NonBreaking);
    }
    if upgrading_to_prerelease {
        actions.push(LatestKey::Prerelease);
    }
    actions
}

/// The bulk install-split actions of the selection (the old
/// `BulkUpdateCard`'s `SplitButton` availability).
pub fn bulk_install_actions_for(mode: &BulkUpdateMode, prerelease_enabled: bool) -> Vec<LatestKey> {
    let mut actions = Vec::new();
    // An empty selection offers nothing: the old card collapses while
    // `has_packages` is false, so its split button never shows actions.
    if !mode.has_packages {
        return actions;
    }
    if mode.can_install_or_upgrade_stable {
        actions.push(LatestKey::Stable);
    }
    if mode.can_install_or_upgrade_non_breaking && mode.some_stable_is_major_upgrade {
        actions.push(LatestKey::NonBreaking);
    }
    // Even if all selected packages are stable, their dependencies may
    // have prerelease versions, which the stable options avoid.
    if (!mode.all_latest_is_stable || prerelease_enabled) && mode.can_install_or_upgrade {
        actions.push(LatestKey::Prerelease);
    }
    actions
}

/// Whether the project is a VRChat project (any installed VRCSDK package).
pub fn is_vrc_project(details: &TauriProjectDetails) -> bool {
    details
        .installed_packages
        .iter()
        .any(|(id, _)| VRCSDK_PACKAGES.contains(&id.as_str()))
}

/// The Unity version list the selector offers: the unique paths sorted
/// descending; VRChat projects split into the SDK-supported and the
/// unsupported ones (the old `UnityVersionSelector`).
pub fn unity_version_list_for(names: &[String], is_vrc: bool) -> Vec<UnityVersionEntry> {
    if !is_vrc {
        return names
            .iter()
            .map(|name| UnityVersionEntry {
                name: name.clone(),
                unsupported: false,
            })
            .collect();
    }
    let supported: Vec<&String> = names
        .iter()
        .filter(|name| VRCSDK_UNITY_VERSIONS.contains(&name.as_str()))
        .collect();
    let unsupported: Vec<&String> = names
        .iter()
        .filter(|name| !VRCSDK_UNITY_VERSIONS.contains(&name.as_str()))
        .collect();
    if unsupported.is_empty() {
        return names
            .iter()
            .map(|name| UnityVersionEntry {
                name: name.clone(),
                unsupported: false,
            })
            .collect();
    }
    supported
        .into_iter()
        .map(|name| UnityVersionEntry {
            name: name.clone(),
            unsupported: false,
        })
        .chain(unsupported.into_iter().map(|name| UnityVersionEntry {
            name: name.clone(),
            unsupported: true,
        }))
        .collect()
}

/// Test-only: the Unity migration cards the page renders (the old
/// `MigrationCards`), in the old order. VRChat projects only.
#[cfg(test)]
fn migration_cards_for(
    details: &TauriProjectDetails,
    unity_versions: &TauriUnityVersions,
) -> Vec<MigrationCard> {
    migration_requests_for(details, unity_versions)
        .into_iter()
        .map(|request| request.card)
        .collect()
}

/// The unique Unity version names sorted descending the way the old
/// selector sorts them (`compareUnityVersionString` descending).
pub fn unity_version_names(unity_versions: &TauriUnityVersions) -> Vec<String> {
    let mut names: Vec<String> = unity_versions
        .unity_paths
        .iter()
        .map(|(_, version, _)| version.clone())
        .collect();
    names.sort_by(|a, b| compare_unity_version_string(b, a));
    names.dedup();
    names
}

/// The applied-operation effects: the old `showToast` plus the
/// `post-package-changes` event (clearing the selection) and the
/// invalidation of the four queries.
fn after_applied(
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    operation: &RequestedOperation,
    locales: &LocaleSet,
    language: Language,
    effects: &mut Vec<ManageEffect>,
) {
    for message in toast_for_operation(operation) {
        match message {
            ToastMessage::Success { key, values } => {
                let built = values
                    .into_iter()
                    .fold(Values::new(), |values, (name, value)| {
                        values.var(name, value)
                    });
                effects.push(ManageEffect::Toast {
                    kind: ToastKind::Success,
                    title: locales.t(language, key, &built).into_owned(),
                });
            }
            ToastMessage::Info { key } => effects.push(ManageEffect::Toast {
                kind: ToastKind::Info,
                title: locales.t(language, key, &Values::new()).into_owned(),
            }),
        }
    }
    selected.clear();
    *anchor = None;
    effects.push(ManageEffect::Reload);
}

/// The failed-operation effects: handleable missing dependencies open
/// their dialog, everything else raises the old `toastThrownError`.
fn fail_operation(
    missing_dependencies: &mut Option<Vec<(String, String)>>,
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    err: alcom_core::error::RustError,
    locales: &LocaleSet,
    language: Language,
    effects: &mut Vec<ManageEffect>,
) {
    // The old `onSettled` ran on the failure path too: the selection
    // clears and the queries invalidate. (The old UI settles once the
    // missing-dependencies dialog closes; settling here reaches the same
    // end state one interaction earlier.)
    selected.clear();
    *anchor = None;
    effects.push(ManageEffect::Reload);
    match err {
        alcom_core::error::RustError::Handleable {
            body: alcom_core::error::HandleableRustError::MissingDependencies { dependencies },
            ..
        } => {
            *missing_dependencies = Some(
                dependencies
                    .iter()
                    .map(|(name, version)| (name.to_string(), version.to_string()))
                    .collect(),
            );
        }
        other => {
            log::error!("manage operation failed: {other:?}");
            if let Some(title) = thrown_error_title(other, locales, language) {
                effects.push(ManageEffect::Toast {
                    kind: ToastKind::Error,
                    title,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manage::rows::InstalledInfo;
    use alcom_core::dto::TauriVersion;

    fn version(major: u64, minor: u64, patch: u64) -> TauriVersion {
        TauriVersion {
            major,
            minor,
            patch,
            pre: String::new(),
            build: String::new(),
        }
    }

    fn base(name: &str, version: TauriVersion) -> TauriBasePackageInfo {
        TauriBasePackageInfo {
            name: name.to_string(),
            display_name: Some(name.to_string()),
            description: None,
            keywords: Vec::new(),
            version,
            unity: None,
            changelog_url: None,
            documentation_url: None,
            vpm_dependencies: Vec::new(),
            legacy_packages: Vec::new(),
            is_yanked: false,
        }
    }

    fn package(name: &str, version: TauriVersion) -> TauriPackage {
        TauriPackage {
            base: base(name, version),
            source: alcom_core::dto::TauriPackageSource::Remote {
                id: name.to_string(),
                display_name: name.to_string(),
            },
        }
    }

    fn row(id: &str) -> PackageRowInfo {
        PackageRowInfo {
            id: id.to_string(),
            info_source: version(1, 0, 0),
            display_name: id.to_string(),
            description: String::new(),
            keywords: Vec::new(),
            unity_compatible: Vec::new(),
            unity_incompatible: Vec::new(),
            sources: vec!["User".to_string()],
            is_there_source: true,
            visible_sources: vec!["User".to_string()],
            installed: None,
            latest: PackageLatestInfo::None,
            stable_latest: PackageLatestInfo::None,
            non_breaking_stable_latest: PackageLatestInfo::None,
            changelog_url: None,
            documentation_url: None,
        }
    }

    fn details(unity: (u16, u8), unity_str: &str, installed: &[&str]) -> TauriProjectDetails {
        TauriProjectDetails {
            unity,
            unity_str: unity_str.to_string(),
            unity_revision: None,
            installed_packages: installed
                .iter()
                .map(|id| (id.to_string(), base(id, version(1, 0, 0))))
                .collect(),
            should_resolve: false,
            display_name: None,
        }
    }

    fn unity_versions() -> TauriUnityVersions {
        TauriUnityVersions {
            unity_paths: Vec::new(),
            recommended_version: "2022.3.62f1".to_string(),
            install_recommended_version_link: String::new(),
            recommended_6000_0_version: "6000.0.38f1".to_string(),
            install_recommended_6000_0_version_link: String::new(),
        }
    }

    fn installed(version: TauriVersion) -> InstalledInfo {
        InstalledInfo {
            version,
            yanked: false,
        }
    }

    #[test]
    fn search_filters_on_display_name_id_and_keywords() {
        let mut rows = vec![row("com.a"), row("com.b")];
        rows[0].display_name = "Alpha".to_string();
        rows[0].keywords = vec!["Zeta".to_string()];
        rows[1].display_name = "Beta".to_string();

        assert_eq!(filtered_indices(&rows, ""), vec![0, 1]);
        assert_eq!(filtered_indices(&rows, "alph"), vec![0]);
        assert_eq!(filtered_indices(&rows, "com.b"), vec![1]);
        assert_eq!(filtered_indices(&rows, "ZET"), vec![0]);
        assert_eq!(filtered_indices(&rows, "missing"), Vec::<usize>::new());
    }

    #[test]
    fn hidden_rows_leave_the_list_until_the_disclosure_expands() {
        let mut rows = vec![row("com.a"), row("com.hidden")];
        rows[1].visible_sources = Vec::new(); // hidden: sources exist but none visible
        assert_eq!(visible_indices(&rows, ""), vec![0]);
        assert_eq!(hidden_indices(&rows, ""), vec![1]);
        assert_eq!(hidden_count(&rows, ""), 1);
    }

    #[test]
    fn selection_toggles_and_filters_to_existing_rows() {
        let rows = vec![row("com.a"), row("com.b")];
        let mut selected = Vec::new();
        toggle_selection(&mut selected, &rows, 0);
        toggle_selection(&mut selected, &rows, 1);
        assert_eq!(selected, vec!["com.a".to_string(), "com.b".to_string()]);
        toggle_selection(&mut selected, &rows, 0);
        assert_eq!(selected, vec!["com.b".to_string()]);
        // a stale id (the row vanished) drops out of the bulk set
        let mut stale = vec!["com.gone".to_string()];
        toggle_selection(&mut stale, &rows, 1);
        assert_eq!(selected_ids(&rows, &stale), vec!["com.b".to_string()]);
    }

    fn upgradable_row(id: &str) -> PackageRowInfo {
        let mut row = row(id);
        row.latest = PackageLatestInfo::Upgradable {
            pkg: package(id, version(1, 1, 0)),
            has_unity_incompatible_latest: false,
        };
        row.stable_latest = row.latest.clone();
        row
    }

    #[test]
    fn shift_range_selection_covers_the_rendered_order() {
        let mut rows = vec![upgradable_row("com.a"), upgradable_row("com.b")];
        rows.push(row("com.plain")); // not bulk-updatable: the range skips it
        rows.push(upgradable_row("com.c"));
        let mut selected = vec!["com.a".to_string()];

        // forward range from the anchor (com.a) to com.c: com.b and com.c
        // join, com.plain stays out
        assert!(shift_range_selection(
            &rows,
            &mut selected,
            "com.a",
            3,
            "",
            false
        ));
        assert_eq!(
            selected,
            vec![
                "com.a".to_string(),
                "com.b".to_string(),
                "com.c".to_string()
            ]
        );

        // reverse range from com.c back to com.a unchecks everything
        // (the target is already checked, like the old `prev`)
        selected = vec![
            "com.a".to_string(),
            "com.b".to_string(),
            "com.c".to_string(),
        ];
        assert!(shift_range_selection(
            &rows,
            &mut selected,
            "com.c",
            0,
            "",
            false
        ));
        assert!(selected.is_empty());

        // a hidden target falls back without the expansion and joins the
        // range with it
        let mut rows = vec![upgradable_row("com.a"), upgradable_row("com.hidden")];
        rows[1].visible_sources = Vec::new();
        let mut selected = Vec::<String>::new();
        assert!(!shift_range_selection(
            &rows,
            &mut selected,
            "com.a",
            1,
            "",
            false
        ));
        assert!(shift_range_selection(
            &rows,
            &mut selected,
            "com.a",
            1,
            "",
            true
        ));
        assert_eq!(
            selected,
            vec!["com.a".to_string(), "com.hidden".to_string()]
        );

        // a missing anchor falls back to the plain toggle
        let rows = vec![upgradable_row("com.a")];
        let mut selected = Vec::<String>::new();
        assert!(!shift_range_selection(
            &rows,
            &mut selected,
            "com.gone",
            0,
            "",
            false
        ));
    }

    #[test]
    fn upgrade_all_actions_follow_the_old_availability_rules() {
        // nothing upgradable: no actions
        let rows = vec![row("com.a")];
        assert!(upgrade_all_actions_for(&rows).is_empty());

        // installed older than the stable latest: stable action only
        let mut rows = vec![row("com.a")];
        rows[0].installed = Some(installed(version(1, 0, 0)));
        rows[0].stable_latest = PackageLatestInfo::Upgradable {
            pkg: package("com.a", version(1, 1, 0)),
            has_unity_incompatible_latest: false,
        };
        rows[0].non_breaking_stable_latest = rows[0].stable_latest.clone();
        rows[0].latest = rows[0].stable_latest.clone();
        assert_eq!(upgrade_all_actions_for(&rows), vec![LatestKey::Stable]);

        // a prerelease latest adds the prerelease action
        rows[0].latest = PackageLatestInfo::Upgradable {
            pkg: package(
                "com.a",
                TauriVersion {
                    major: 1,
                    minor: 1,
                    patch: 0,
                    pre: "beta".to_string(),
                    build: String::new(),
                },
            ),
            has_unity_incompatible_latest: false,
        };
        assert_eq!(
            upgrade_all_actions_for(&rows),
            vec![LatestKey::Stable, LatestKey::Prerelease]
        );
    }

    #[test]
    fn bulk_install_actions_gate_on_the_selection_mode() {
        let rows = vec![row("com.a")];
        // empty selection: no actions at all
        let mode = bulk_mode_for(&rows, &[]);
        assert!(bulk_install_actions_for(&mode, false).is_empty());
        assert!(!mode.has_packages);

        // all-stable selection: stable only, no prerelease split
        let mut rows = vec![row("com.a")];
        rows[0].installed = Some(installed(version(1, 0, 0)));
        rows[0].stable_latest = PackageLatestInfo::Upgradable {
            pkg: package("com.a", version(1, 1, 0)),
            has_unity_incompatible_latest: false,
        };
        rows[0].latest = rows[0].stable_latest.clone();
        rows[0].non_breaking_stable_latest = rows[0].stable_latest.clone();
        let mode = bulk_mode_for(&rows, &["com.a".to_string()]);
        assert_eq!(
            bulk_install_actions_for(&mode, false),
            vec![LatestKey::Stable]
        );
        // with the setting on, the prerelease option joins
        assert_eq!(
            bulk_install_actions_for(&mode, true),
            vec![LatestKey::Stable, LatestKey::Prerelease]
        );
    }

    #[test]
    fn migration_cards_follow_the_old_conditions() {
        let unity_versions = unity_versions();

        // the fixture's shape: 2022.3.62f1 == recommended → only the 6000.0 card
        let current = details((2022, 3), "2022.3.62f1", &["com.vrchat.base"]);
        assert_eq!(
            migration_cards_for(&current, &unity_versions),
            vec![MigrationCard::Major {
                current: "2022".to_string(),
                target: "6.0".to_string(),
            }]
        );

        // an older 2022 patch adds the patch card before the major one
        let older = details((2022, 3), "2022.3.50f1", &["com.vrchat.base"]);
        assert_eq!(
            migration_cards_for(&older, &unity_versions),
            vec![
                MigrationCard::Patch {
                    major: "2022".to_string()
                },
                MigrationCard::Major {
                    current: "2022".to_string(),
                    target: "6.0".to_string(),
                },
            ]
        );

        // 2019 projects get the 2022 major card
        let legacy = details((2019, 4), "2019.4.31f1", &["com.vrchat.base"]);
        assert_eq!(
            migration_cards_for(&legacy, &unity_versions),
            vec![MigrationCard::Major {
                current: "2019".to_string(),
                target: "2022".to_string(),
            }]
        );

        // non-VRChat projects get nothing
        let other = details((2022, 3), "2022.3.62f1", &["com.example.other"]);
        assert!(migration_cards_for(&other, &unity_versions).is_empty());

        // china variants get the china card
        let china = details((2022, 3), "2022.3.6f1c2", &["com.vrchat.base"]);
        assert_eq!(
            migration_cards_for(&china, &unity_versions),
            vec![
                MigrationCard::Patch {
                    major: "2022".to_string()
                },
                MigrationCard::Major {
                    current: "2022".to_string(),
                    target: "6.0".to_string(),
                },
                MigrationCard::China,
            ]
        );
    }

    #[test]
    fn unity_version_names_sort_descending_and_dedup() {
        let mut versions = unity_versions();
        versions.unity_paths = vec![
            (
                "/opt/unity/2022".to_string(),
                "2022.3.62f1".to_string(),
                false,
            ),
            (
                "/opt/unity/6000".to_string(),
                "6000.0.38f1".to_string(),
                false,
            ),
            (
                "/opt/unity/old".to_string(),
                "2019.4.31f1".to_string(),
                false,
            ),
            (
                "/opt/unity/2022b".to_string(),
                "2022.3.62f1".to_string(),
                false,
            ),
        ];
        assert_eq!(
            unity_version_names(&versions),
            vec![
                "6000.0.38f1".to_string(),
                "2022.3.62f1".to_string(),
                "2019.4.31f1".to_string(),
            ]
        );
    }

    #[test]
    fn vrc_projects_split_the_unity_list_into_supported_and_unsupported() {
        let names = vec![
            "2022.3.62f1".to_string(),
            "6000.0.67f1".to_string(),
            "2019.4.31f1".to_string(),
        ];
        let list = unity_version_list_for(&names, true);
        assert_eq!(
            list,
            vec![
                UnityVersionEntry {
                    name: "6000.0.67f1".to_string(),
                    unsupported: false
                },
                UnityVersionEntry {
                    name: "2019.4.31f1".to_string(),
                    unsupported: false
                },
                UnityVersionEntry {
                    name: "2022.3.62f1".to_string(),
                    unsupported: true
                },
            ]
        );
        // non-VRChat projects keep the plain descending list
        let list = unity_version_list_for(&names, false);
        assert!(list.iter().all(|entry| !entry.unsupported));
    }

    #[test]
    fn row_bulk_availability_follows_the_selection_mode() {
        let mut rows = vec![row("com.installed"), row("com.installable")];
        rows[0].installed = Some(installed(version(1, 0, 0)));
        rows[1].latest = PackageLatestInfo::Contains {
            pkg: package("com.installable", version(1, 0, 0)),
            has_unity_incompatible_latest: false,
        };
        // empty selection: both offer something
        assert!(row_bulk_available(&rows, &[], &rows[0]));
        assert!(row_bulk_available(&rows, &[], &rows[1]));
        // selecting the installed one drops the install-only row
        let selected = vec!["com.installed".to_string()];
        assert!(row_bulk_available(&rows, &selected, &rows[0]));
        assert!(!row_bulk_available(&rows, &selected, &rows[1]));
    }

    /// The project menu's item keys (ticket #030): the old
    /// `DropdownMenuContentBody`'s fixed order, with the forget-unity-path
    /// entry inserted right after the launch options — and only while the
    /// project has a saved Unity path (the old `unityPath &&`).
    #[test]
    fn project_menu_keys_follow_the_old_visibility_and_order() {
        use crate::manage::render::project_menu_keys;

        let without = project_menu_keys(&None);
        assert_eq!(
            without,
            vec![
                "projects:menuitem:change launch options",
                "projects:menuitem:open directory",
                "projects:menuitem:copy project",
                "projects:set project display name",
                "projects:menuitem:backup",
                "projects:remove project",
            ]
        );

        // A saved path shows the entry between the launch options and the
        // open-directory entry.
        assert_eq!(
            project_menu_keys(&Some(Some("/opt/unity".to_string()))),
            vec![
                "projects:menuitem:change launch options",
                "projects:menuitem:forget unity path",
                "projects:menuitem:open directory",
                "projects:menuitem:copy project",
                "projects:set project display name",
                "projects:menuitem:backup",
                "projects:remove project",
            ]
        );

        // Fetched-but-empty and not-yet-fetched both hide it.
        assert_eq!(project_menu_keys(&Some(None)), without);
    }

    /// The forget entry's label carries the ja `<br>` through the rich-text
    /// pipeline: the old `<Trans>` renders it as a line break
    /// (`transKeepBasicHtmlNodesFor` keeps `br`), so the label must never
    /// show the raw markup. Every other locale is the plain translation.
    #[test]
    fn project_menu_label_renders_the_ja_break() {
        use crate::manage::render::project_menu_label;

        let locales = LocaleSet::embedded().unwrap();
        let ja = project_menu_label(
            &locales,
            Language::Ja,
            "projects:menuitem:forget unity path",
        );
        assert!(ja.contains('\n'), "the ja break must render: {ja:?}");
        assert!(!ja.contains("<br"), "raw markup leaked: {ja:?}");
        let en = project_menu_label(
            &locales,
            Language::En,
            "projects:menuitem:forget unity path",
        );
        assert_eq!(en, "Forget Unity for this Project");
    }

    /// The BackingUp drain: queued archive-progress events land on the
    /// dialog's state by the old `BackupProjectDialog`'s adoption rule —
    /// a behind snapshot never replaces a newer one — and the finished
    /// event settles the phase with the archive path.
    #[test]
    fn backing_up_drain_adopts_the_newest_snapshot() {
        fn snap(proceed: usize, line: &str) -> BackupProgress {
            BackupProgress {
                proceed,
                total: 42,
                last_proceed: line.to_string(),
            }
        }
        let mut progress = BackupProgress::initial();
        let mut queue: Vec<TaskEvent<BackupProgress, String>> = vec![
            TaskEvent::Started,
            TaskEvent::Progress(snap(0, "Collecting files")),
            TaskEvent::Progress(snap(3, "Assets/scene.txt")),
            // An equal proceed still replaces the snapshot (the line moves).
            TaskEvent::Progress(snap(3, "finalizing...")),
            // A behind snapshot (a lagging wake) never lands.
            TaskEvent::Progress(snap(2, "stale.txt")),
        ];
        assert!(
            drain_archive_queue(&mut queue, &mut progress).is_none(),
            "an unfinished queue settles nothing"
        );
        assert_eq!(progress.proceed, 3);
        assert_eq!(progress.total, 42);
        assert_eq!(progress.last_proceed, "finalizing...");

        let mut queue = vec![TaskEvent::Finished(
            Ok("/backups/MyProject.zip".to_string()),
        )];
        let settled = drain_archive_queue(&mut queue, &mut progress);
        let Some(MigrationSettled::Done(path)) = settled else {
            panic!("the finished event settles the phase with the archive path");
        };
        assert_eq!(path, "/backups/MyProject.zip");
    }
}
