/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! The packages page (ticket #017): the old UI's `/packages/*` routes in one
//! screen with the tab selector — repositories, user-packages and templates
//! (`vrc-get-gui/app/_main/packages/`).
//!
//! The module is the port of the old route's state: the per-tab queries, the
//! repositories table's show/hide, reorder and dialog flows, the templates
//! table's favorites and row actions, the user-packages table's add/remove,
//! and the import/export file flows. Long-running operations (the repository
//! download, the import download with progress) ride [`crate::background`]'s
//! tracked tasks. Closing a download dialog aborts the pending request.
//! Saving starts only after a separate confirmation.
//!
//! Deliberate residuals (the ticket report carries them):
//! - the template editor dialog (create/edit/duplicate) is a logged seam:
//!   the old `TemplateEditor` needs the autocomplete combobox kit, which the
//!   ticket's scope (list, favorites, import/export) does not require;
//! - tooltips are the carried skip from the earlier reviews;
//! - the drag autoscroll (the old `useDragAutoScroll`) has no gpui
//!   scroll-to-edge equivalent yet, and the drop animation rides the old
//!   `guiAnimation` flag the fixture disables; the drag itself reorders
//!   through [`crate::widgets::reorder::DragReorderList`].

pub(crate) mod local;
pub mod render;
pub mod repositories;
pub(crate) mod sources;
pub mod templates;
pub mod user_packages;

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use alcom_core::error::RustError;
use alcom_core::operations::packages::{
    AddUserPackagesOutcome, TauriDownloadRepository, TauriDuplicatedReason,
    TauriRemoteRepositoryInfo, TauriRepositoriesInfo, TauriRepositoryDescriptor, TauriUserPackage,
};
use alcom_core::operations::projects::TauriProjectCreationInformation;
use alcom_core::state::TemplatesState;
use alcom_core::templates::{TauriImportDuplicated, TauriImportTemplateResult};
use gpui::{FocusHandle, Pixels, Point};
use indexmap::IndexMap;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, TrackedOperation, spawn_task_with_wake};
use crate::i18n::Values;
use crate::widgets::toast::ToastKind;

/// The packages page's tabs, in the old tab selector's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackagesTab {
    /// `/packages/repositories/`.
    Repositories,
    /// `/packages/user-packages/`.
    UserPackages,
    /// `/packages/templates/`.
    Templates,
}

impl PackagesTab {
    /// The tabs in the selector's order.
    pub const ALL: [Self; 3] = [Self::Repositories, Self::UserPackages, Self::Templates];

    /// The tab's label key (the old `HeadingPageName`'s `tc` calls).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Repositories => "packages:repositories",
            Self::UserPackages => "packages:user packages",
            Self::Templates => "packages:templates",
        }
    }

    /// The tab's index in the selector.
    pub fn index(self) -> usize {
        match self {
            Self::Repositories => 0,
            Self::UserPackages => 1,
            Self::Templates => 2,
        }
    }
}

/// One query's load state (the old react-query suspense states).
#[derive(Debug)]
pub enum TabLoad<T> {
    /// Nothing loaded yet.
    NotLoaded,
    /// A load is in flight (the old suspense fallback).
    Loading,
    /// Loaded successfully.
    Loaded(T),
    /// The last load failed.
    Failed(String),
}

impl<T> TabLoad<T> {
    /// Whether the query is still loading.
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::NotLoaded | Self::Loading)
    }

    /// The loaded data, when there is any.
    pub fn data(&self) -> Option<&T> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }

    /// The loaded data, mutably.
    pub fn data_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Loaded(data) => Some(data),
            _ => None,
        }
    }
}

/// One tracked background operation: the worker plus its event channel.
struct Slot<P, R> {
    token: TrackedOperation,
    rx: UnboundedReceiver<TaskEvent<P, R>>,
}

/// The outcome of polling one slot's channel.
enum Drained<P, R> {
    /// The channel was empty (or the slot is gone).
    Nothing,
    /// The latest progress value (the old command's progress event).
    Progress(P),
    /// The task finished.
    Finished(Result<R, RustError>),
}

/// Polls one slot: `Started` is ignored, the latest `Progress` is kept, and
/// a `Finished` clears the slot (the worker is done; dropping the tracked
/// operation does not abort it).
fn poll_slot<P, R>(holder: &mut Option<Slot<P, R>>) -> Drained<P, R> {
    let mut latest = Drained::Nothing;
    if let Some(slot) = holder.as_mut() {
        while let Ok(event) = slot.rx.try_recv() {
            latest = match event {
                TaskEvent::Started => Drained::Nothing,
                TaskEvent::Progress(progress) => Drained::Progress(progress),
                TaskEvent::Finished(result) => Drained::Finished(result),
            };
            if matches!(latest, Drained::Finished(_)) {
                break;
            }
        }
    }
    if matches!(latest, Drained::Finished(_)) {
        *holder = None;
    }
    latest
}

/// One header row of the add-repository dialog.
pub use repositories::HeaderRow;

/// The add-repository dialog's phases (the old `addRepositoryImpl`'s dialog
/// replacements).
pub enum AddRepositoryDialog {
    /// `EnteringRepositoryInfo`: the url field and the collapsible header
    /// table.
    Entering {
        /// The url field's value.
        url: String,
        /// Whether the headers `<details>` is expanded.
        headers_open: bool,
        /// The header rows.
        rows: Vec<HeaderRow>,
    },
    /// `LoadingRepository`: the download is in flight.
    Downloading,
    /// `Duplicated`: the repository was already added.
    Duplicated {
        /// Why it is duplicated.
        reason: TauriDuplicatedReason,
        /// The duplicated repository's id or URL.
        duplicated_name: String,
    },
    /// `Confirming`: the downloaded repository's confirmation.
    Confirming {
        /// The downloaded repository info.
        info: TauriRemoteRepositoryInfo,
        /// The url the download ran against.
        url: String,
        /// The headers the user entered.
        headers: IndexMap<Box<str>, Box<str>>,
    },
}

/// The import-repositories dialog's phases (the old `importRepositories`'s
/// dialog chain).
pub enum ImportDialog {
    /// `ConfirmingRepositoryList`: the parsed file's repositories and
    /// unparsable lines.
    ConfirmingList {
        /// The parsed file content.
        parsed: alcom_core::operations::packages::TauriParsedRepositories,
    },
    /// `LoadingRepositories`: the downloads are in flight.
    Downloading {
        /// The finished downloads.
        downloaded: usize,
        /// The total downloads.
        total: usize,
    },
    /// `ConfirmingPackages`: the per-repository download outcomes.
    ConfirmingPackages {
        /// The descriptors with their download outcomes.
        pairs: Vec<(TauriRepositoryDescriptor, TauriDownloadRepository)>,
        /// The expanded accordion item (the old Radix `Accordion`'s single
        /// open, collapsible item); `None` keeps all collapsed.
        open: Option<usize>,
    },
    /// `AddingRepositories`: the adds are in flight.
    Adding,
}

/// The remove-repository confirmation (the old `RemoveRepositoryDialog`).
pub struct RemoveRepoDialog {
    /// The repository's display name.
    pub display_name: String,
    /// The repository's index in the settings.
    pub index: usize,
    /// The repository's id (the delete verification's expected id).
    pub id: String,
}

/// The remove-template confirmation (the old `RemoveTemplateConfirmDialog`).
pub struct RemoveTemplateDialog {
    /// The template's display name.
    pub display_name: String,
    /// The template's id.
    pub id: String,
}

/// The remove-user-package confirmation (the old inline `<Dialog>`).
pub struct RemoveUserPackageDialog {
    /// The package's display name.
    pub display_name: String,
    /// The package's path.
    pub path: String,
}

/// The import-override dialog's state (the old `AskOverride`).
pub struct ImportOverrideDialog {
    /// The duplicates the import reported.
    pub duplicates: Vec<TauriImportDuplicated>,
    /// The checked override rows (all checked on open).
    pub checked: Vec<usize>,
    /// The imported count the follow-up toast adds to.
    pub imported: usize,
}

/// The screen's dialog stack (one at a time, like the old single dialogs).
pub enum PackagesDialog {
    /// The add-repository flow.
    AddRepository(AddRepositoryDialog),
    /// The import-repositories flow.
    Import(ImportDialog),
    /// The remove-repository confirmation.
    RemoveRepo(RemoveRepoDialog),
    /// The remove-template confirmation.
    RemoveTemplate(RemoveTemplateDialog),
    /// The remove-user-package confirmation.
    RemoveUserPackage(RemoveUserPackageDialog),
    /// The template import's override dialog.
    ImportOverride(ImportOverrideDialog),
}

/// One effect the screen asks [`crate::projects_view::ProjectsView`] to
/// apply: the screen cannot push toasts or open native dialogs itself.
pub enum PackagesEffect {
    /// Raise a toast: the locale key and its interpolation values.
    Toast {
        /// The toast kind.
        kind: ToastKind,
        /// The locale key.
        key: &'static str,
        /// The key's interpolation values.
        values: Values,
    },
    /// Surface a thrown core error (the old `toastThrownError`).
    Thrown(RustError),
    /// Open the native file/folder picker (the old tauri dialog plugin);
    /// the view runs it and feeds the result back through
    /// [`PackagesScreen::picked`].
    Pick(PickKind),
}

/// The native picker the screen needs (the old commands' tauri dialogs).
pub enum PickKind {
    /// `environmentImportRepositoryPick`: one repositories file.
    ImportRepositories,
    /// `environmentExportRepositories`: the save dialog for
    /// `repositories.alcomrepositories`.
    ExportRepositories,
    /// Save a snapshot of the redacted list the user reviewed.
    SavePreview(String),
    /// `environmentImportTemplate`: one or more `.alcomtemplate` files.
    ImportTemplates,
    /// `environmentAddUserPackageWithPicker`: one or more package folders.
    AddUserPackages,
    /// The template export's save dialog, seeded with the prepared display
    /// name.
    ExportTemplate {
        /// The template's display name (the suggested file name's stem).
        display_name: String,
    },
}

/// The url and header pairs an add-repository download request carries,
/// stashed for the Confirming phase.
type AddDownloadCtx = (String, IndexMap<Box<str>, Box<str>>);

/// The flat `header_fhs` index of the add-repository dialog's header row
/// `row` name or value field (the name is even, the value odd).
pub(crate) fn header_fh_index(row: usize, value: bool) -> usize {
    row * 2 + usize::from(value)
}

/// The (row, is_value) pair encoded in a `header_fhs` flat index.
pub(crate) fn header_fh_decode(index: usize) -> (usize, bool) {
    (index / 2, index % 2 == 1)
}

/// The packages page's screen state.
pub struct PackagesScreen {
    pub(crate) changed: Arc<tokio::sync::Notify>,
    pub(crate) listener: Option<gpui::Task<()>>,
    pub(crate) sources: sources::Workspace,
    pub(crate) local: local::Workspace,
    /// The app environment the operations run against.
    env: AppEnv,
    /// The template cache the old GUI's managed `TemplatesState` role.
    templates: Arc<TemplatesState>,
    /// The visible tab.
    tab: PackagesTab,
    /// The repositories query.
    repos: TabLoad<TauriRepositoriesInfo>,
    /// The user-packages query.
    user_packages: TabLoad<Vec<TauriUserPackage>>,
    /// The project-creation-information query (the templates tab).
    creation: TabLoad<TauriProjectCreationInformation>,
    /// The repositories search query.
    search: String,
    /// The clock the relative dates render against (the capture seed pins
    /// it; the runtime uses the wall clock).
    now_ms: i64,
    /// The search field's focus handle (the old `searchRef`).
    pub search_fh: Option<FocusHandle>,
    /// The add-repository url field's focus handle.
    pub url_fh: Option<FocusHandle>,
    /// The header table's focus handles, two per row (name, value).
    pub header_fhs: Vec<FocusHandle>,
    /// The tab split's chevron menu position (the old `DropdownMenu`);
    /// `None` keeps the menu closed.
    pub chevron_menu_at: Option<Point<Pixels>>,
    /// The template row's ellipsis menu: the template id and the position.
    pub row_menu_at: Option<(String, Point<Pixels>)>,
    /// The add-repository dialog's url-field autofocus (the old Radix
    /// dialog focuses the first tabbable element on open).
    pub pending_url_focus: bool,
    /// Focus handles for the chevron menu's items.
    pub chevron_menu_handles: Vec<FocusHandle>,
    /// Focus handles for the row menu's items.
    pub row_menu_handles: Vec<FocusHandle>,

    /// The visibility toggle's task.
    visibility: Option<Slot<(), ()>>,
    /// The reorder's task.
    reorder: Option<Slot<(), ()>>,
    /// The remove-repository's task.
    remove_repo: Option<Slot<(), ()>>,
    /// The add-repository download's task.
    add_download: Option<Slot<(), TauriDownloadRepository>>,
    /// The add-repository download's request context (url, headers) for
    /// the Confirming phase.
    add_download_ctx: Option<AddDownloadCtx>,
    /// The add-repository's post-confirm add task.
    add_confirm: Option<Slot<(), ()>>,
    /// The import download's task (progress + cancel).
    import_download: Option<Slot<usize, Vec<(TauriRepositoryDescriptor, TauriDownloadRepository)>>>,
    /// The import's post-confirm add task.
    import_add: Option<Slot<(), ()>>,
    /// The repositories export's task.
    export_repos: Option<Slot<(), ()>>,
    /// The user-package add's task.
    add_user_pkg: Option<Slot<(), AddUserPackagesOutcome>>,
    /// The user-package remove's task.
    remove_user_pkg: Option<Slot<(), ()>>,
    /// The template remove's task.
    remove_template: Option<Slot<(), ()>>,
    /// The template favorite's task.
    favorite: Option<Slot<(), ()>>,
    /// The favorite list to restore on a failed favorite write (the old
    /// mutation's `onError` cache restore).
    favorite_rollback: Option<Vec<String>>,
    /// The template export's copy task.
    export_template: Option<Slot<(), ()>>,
    /// The template export's prepared context (id, resolved source path).
    export_template_ctx: Option<(String, PathBuf)>,
    /// The template import's task.
    import_template: Option<Slot<(), TauriImportTemplateResult>>,
    /// The template import override's task.
    import_override: Option<Slot<(), usize>>,
    /// The template import's imported base for the override toast.
    override_imported_base: Option<usize>,
    /// The repositories load's task.
    repos_load: Option<Slot<(), TauriRepositoriesInfo>>,
    /// The user-packages load's task.
    user_packages_load: Option<Slot<(), Vec<TauriUserPackage>>>,
    /// The creation-information load's task.
    creation_load: Option<Slot<(), TauriProjectCreationInformation>>,
    /// The open dialog.
    dialog: Option<PackagesDialog>,
    /// The queued effects.
    pending_effects: Vec<PackagesEffect>,
}

impl PackagesScreen {
    fn wake(&self) -> impl FnOnce() + Send + 'static {
        let changed = self.changed.clone();
        move || changed.notify_one()
    }

    /// Builds the screen for the repositories tab (the sidebar's
    /// `/packages/repositories` entry) and runs its query.
    pub fn new(env: AppEnv) -> Self {
        let mut screen = Self {
            changed: Default::default(),
            listener: None,
            sources: Default::default(),
            local: Default::default(),
            env,
            templates: Arc::new(TemplatesState::default()),
            tab: PackagesTab::Repositories,
            repos: TabLoad::NotLoaded,
            user_packages: TabLoad::NotLoaded,
            creation: TabLoad::NotLoaded,
            search: String::new(),
            now_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or_default(),
            search_fh: None,
            url_fh: None,
            header_fhs: Vec::new(),
            chevron_menu_at: None,
            row_menu_at: None,
            pending_url_focus: false,
            chevron_menu_handles: Vec::new(),
            row_menu_handles: Vec::new(),
            visibility: None,
            reorder: None,
            remove_repo: None,
            add_download: None,
            add_download_ctx: None,
            add_confirm: None,
            import_download: None,
            import_add: None,
            export_repos: None,
            add_user_pkg: None,
            remove_user_pkg: None,
            remove_template: None,
            favorite: None,
            favorite_rollback: None,
            export_template: None,
            export_template_ctx: None,
            import_template: None,
            import_override: None,
            override_imported_base: None,
            repos_load: None,
            user_packages_load: None,
            creation_load: None,
            dialog: None,
            pending_effects: Vec::new(),
        };
        screen.load_repositories();
        screen
    }

    /// The visible tab.
    pub fn tab(&self) -> PackagesTab {
        self.tab
    }

    /// Switches the tab and runs the new tab's query (the old route's
    /// mount-time refetch).
    pub fn select_tab(&mut self, tab: PackagesTab) {
        if self.tab == tab {
            return;
        }
        if self.listener.is_some() || self.sources.native || self.local.native {
            self.local.dismiss();
            self.local.invalidate();
            self.search.clear();
            self.sources.menu = None;
        }
        self.tab = tab;
        self.load_tab();
    }

    /// Runs the visible tab's query.
    pub fn load_tab(&mut self) {
        match self.tab {
            PackagesTab::Repositories => self.load_repositories(),
            PackagesTab::UserPackages => self.load_user_packages(),
            PackagesTab::Templates => self.load_creation(),
        }
    }

    /// Runs the repositories query (the old `environmentRepositoriesInfo`).
    pub fn load_repositories(&mut self) {
        self.sources.loaded = false;
        if self.repos.data().is_none() {
            self.repos = TabLoad::Loading;
        }
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::get_repositories_info(
                &env.settings,
                &env.config,
                &env.io,
            )
            .await
        };
        self.repos_load = Some(self.spawn_op(future));
    }

    /// Runs the user-packages query (the old `environmentGetUserPackages`).
    pub fn load_user_packages(&mut self) {
        self.local.menu = None;
        self.local.invalidate();
        if self.user_packages.data().is_none() {
            self.user_packages = TabLoad::Loading;
        }
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::get_user_packages(&env.settings, &env.io).await
        };
        self.user_packages_load = Some(self.spawn_op(future));
    }

    /// Runs the creation-information query (the old
    /// `environmentProjectCreationInformation`).
    pub fn load_creation(&mut self) {
        self.creation = TabLoad::Loading;
        let env = self.env.clone();
        let templates = Arc::clone(&self.templates);
        let future = async move {
            alcom_core::operations::projects::get_project_creation_information(
                &env.settings,
                &templates,
                &env.config,
                &env.io,
            )
            .await
        };
        self.creation_load = Some(self.spawn_op(future));
    }

    /// The repositories query's load state.
    pub fn repos_load_state(&self) -> &TabLoad<TauriRepositoriesInfo> {
        &self.repos
    }

    /// The user-packages query's load state.
    pub fn user_packages_load_state(&self) -> &TabLoad<Vec<TauriUserPackage>> {
        &self.user_packages
    }

    /// The creation-information query's load state.
    pub fn creation_load_state(&self) -> &TabLoad<TauriProjectCreationInformation> {
        &self.creation
    }

    /// The search query.
    pub fn search(&self) -> &str {
        &self.search
    }

    /// Sets the search query.
    pub fn set_search(&mut self, search: String) {
        self.search = search;
        self.sources.scroll.set_offset(Default::default());
        self.local.scroll.set_offset(Default::default());
    }

    /// The frozen clock the relative dates render against.
    pub fn now_ms(&self) -> i64 {
        self.now_ms
    }

    /// The open dialog, if any.
    pub fn dialog(&self) -> Option<&PackagesDialog> {
        self.dialog.as_ref()
    }

    /// The open dialog, mutably.
    pub fn dialog_mut(&mut self) -> Option<&mut PackagesDialog> {
        self.dialog.as_mut()
    }

    /// The template cache the row actions read.
    pub fn templates_state(&self) -> &Arc<TemplatesState> {
        &self.templates
    }

    fn push_effect(&mut self, effect: PackagesEffect) {
        self.pending_effects.push(effect);
        self.changed.notify_one();
    }

    fn push_toast(&mut self, kind: ToastKind, key: &'static str, values: Values) {
        self.push_effect(PackagesEffect::Toast { kind, key, values });
    }

    /// Spawns `future` as a tracked task and returns its slot.
    fn spawn_op<P, R, F>(&mut self, future: F) -> Slot<P, R>
    where
        P: Send + 'static,
        R: Send + 'static,
        F: Future<Output = Result<R, RustError>> + Send + 'static,
    {
        let cancel = CancelToken::new();
        let (tx, rx) = unbounded_channel();
        Slot {
            token: spawn_task_with_wake(&self.env.tokio, &tx, &cancel, future, self.wake()),
            rx,
        }
    }

    /// Re-reads one tab's query when that tab is the visible one (the old
    /// `invalidateQueries` refetches the mounted query; the tab switch
    /// re-runs the rest).
    fn reload_tab(&mut self, tab: PackagesTab) {
        if self.tab == tab {
            self.load_tab();
        }
    }

    // ------------------------------------------------------------------
    // repositories tab
    // ------------------------------------------------------------------

    /// The visibility checkbox's toggle (the old `setHideRepository`
    /// mutation): issue the command and re-read the list.
    pub fn toggle_visibility(&mut self, repo_id: String, checked: bool) {
        let env = self.env.clone();
        let id = repo_id.clone();
        let future = async move {
            match repositories::visibility_command(checked) {
                repositories::VisibilityCommand::Hide => {
                    alcom_core::operations::packages::hide_repository(&env.config, id).await
                }
                repositories::VisibilityCommand::Show => {
                    alcom_core::operations::packages::show_repository(
                        &env.config,
                        &env.packages,
                        id,
                    )
                    .await
                }
            }
        };
        self.visibility = Some(self.spawn_op(future));
    }

    /// The drag-reorder's drop (the old `reorderMutation`): the displayed
    /// order's `(dragged, target)` positions map back to the settings'
    /// `{index, id}` refs.
    pub fn reorder(&mut self, from: usize, to: usize) {
        let Some(repos) = self.repos.data() else {
            return;
        };
        let refs = repositories::reorder_refs(&repos.user_repositories, from, to);
        if refs.is_empty() {
            return;
        }
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::reorder_repositories(
                &env.settings,
                &env.packages,
                &env.io,
                refs,
            )
            .await
        };
        self.reorder = Some(self.spawn_op(future));
    }

    /// Opens the remove-repository confirmation (the old
    /// `RemoveRepositoryDialog`).
    pub fn open_remove_repo(&mut self, display_name: String, index: usize, id: String) {
        self.dialog = Some(PackagesDialog::RemoveRepo(RemoveRepoDialog {
            display_name,
            index,
            id,
        }));
    }

    /// The remove-repository dialog's confirm (the old button closes the
    /// dialog then mutates; the settle invalidates the query, the failure
    /// throws).
    pub fn confirm_remove_repo(&mut self) {
        let Some(PackagesDialog::RemoveRepo(dialog)) = self.dialog.take() else {
            return;
        };
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::remove_repository(
                &env.settings,
                &env.packages,
                &env.io,
                dialog.index,
                dialog.id,
            )
            .await
        };
        self.remove_repo = Some(self.spawn_op(future));
    }

    /// Opens the add-repository dialog (the old `openAddRepositoryDialog`).
    pub fn open_add_dialog(&mut self) {
        self.dialog = Some(PackagesDialog::AddRepository(
            AddRepositoryDialog::Entering {
                url: String::new(),
                headers_open: false,
                rows: vec![HeaderRow::default()],
            },
        ));
        self.pending_url_focus = true;
    }

    /// Whether the add dialog's Add button is enabled (the old
    /// `hasError`: empty url, invalid header names, invalid header values
    /// or duplicate header names).
    pub fn can_confirm_add(&self) -> bool {
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            rows, url, ..
        })) = &self.dialog
        else {
            return false;
        };
        !repositories::url_invalid(url) && !repositories::validate_headers(rows).any_header_error()
    }

    /// The add dialog's Add button (the old `onAddRepository`): the dialog
    /// hands over the url and headers, and the download starts.
    pub fn confirm_add(&mut self) {
        if !self.can_confirm_add() {
            return;
        }
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            url, rows, ..
        })) = self.dialog.take()
        else {
            return;
        };
        let headers = repositories::headers_map(&rows);
        let env = self.env.clone();
        // The Confirming phase needs the url and headers back; stash them
        // for when the download settles.
        self.add_download_ctx = Some((url.clone(), headers.clone()));
        let future = async move {
            alcom_core::operations::packages::download_repository(
                &env.settings,
                &env.io,
                &env.http,
                url,
                headers,
            )
            .await
        };
        self.dialog = Some(PackagesDialog::AddRepository(
            AddRepositoryDialog::Downloading,
        ));
        self.add_download = Some(self.spawn_op(future));
    }

    /// The Confirming phase's Add button (the old flow: close the dialog,
    /// run the add, toast, invalidate).
    pub fn confirm_add_from_info(&mut self) {
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Confirming {
            url,
            headers,
            info,
        })) = self.dialog.take()
        else {
            return;
        };
        self.sources.adding = Some(info.id);
        let env = self.env.clone();
        let future = async move {
            // The old UI ignores the command's result (a `BadUrl` cannot
            // happen after a successful download of the same url).
            alcom_core::operations::packages::add_repository(
                &env.settings,
                &env.packages,
                &env.io,
                &env.http,
                url,
                headers,
            )
            .await?;
            Ok(())
        };
        self.add_confirm = Some(self.spawn_op(future));
    }

    /// Close the dialog, discard temporary header values and cancel downloads.
    pub fn cancel_dialog(&mut self) {
        if let Some(slot) = self.add_download.take() {
            slot.token.cancel();
        }
        self.clear_review();
        let importing = matches!(
            self.dialog,
            Some(PackagesDialog::Import(ImportDialog::Downloading { .. }))
        );
        self.dialog = None;
        if importing && let Some(slot) = self.import_download.take() {
            slot.token.cancel();
        }
    }

    /// The import flow's entry (the old `importRepositories`): the picker
    /// reads and parses the file, then the confirmation chain opens.
    pub fn start_import(&mut self) {
        self.push_effect(PackagesEffect::Pick(PickKind::ImportRepositories));
    }

    /// The import list confirmation's continue (the old
    /// `ConfirmingRepositoryList`'s `close(repositories)`): the downloads
    /// start with progress.
    pub fn confirm_import_list(&mut self) {
        let Some(PackagesDialog::Import(ImportDialog::ConfirmingList { parsed })) =
            self.dialog.take()
        else {
            return;
        };
        let total = parsed.repositories.len();
        let env = self.env.clone();
        let (tx, rx) = unbounded_channel();
        // The task plumbing keeps its own sender; the future clones the
        // channel for per-repository progress events.
        let tx_for_task = tx.clone();
        let progress = self.changed.clone();
        let future = async move {
            alcom_core::operations::packages::import_download_repositories(
                &env.settings,
                &env.io,
                &env.http,
                parsed.repositories,
                {
                    let tx = tx.clone();
                    move |count| {
                        let _ = tx.send(TaskEvent::Progress(count));
                        progress.notify_one();
                    }
                },
            )
            .await
        };
        let cancel = CancelToken::new();
        self.import_download = Some(Slot {
            token: spawn_task_with_wake(&env.tokio, &tx_for_task, &cancel, future, self.wake()),
            rx,
        });
        self.dialog = Some(PackagesDialog::Import(ImportDialog::Downloading {
            downloaded: 0,
            total,
        }));
    }

    /// The packages confirmation's add (the old `ConfirmingPackages`'s
    /// `add`): the successful downloads' descriptors are added, the toast
    /// and the invalidate follow.
    pub fn confirm_import_packages(&mut self) {
        let Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages { pairs, .. })) =
            self.dialog.take()
        else {
            return;
        };
        let filtered = pairs
            .into_iter()
            .enumerate()
            .filter_map(|(i, pair)| (!self.sources.excluded.contains(&i)).then_some(pair))
            .collect::<Vec<_>>();
        self.sources.adding = filtered.iter().find_map(|(_, result)| match result {
            TauriDownloadRepository::Success { value } => Some(value.id.clone()),
            _ => None,
        });
        let repositories = repositories::import_add_selection(&filtered);
        if repositories.is_empty() {
            self.clear_review();
            return;
        }
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::import_add_repositories(
                &env.settings,
                &env.packages,
                &env.http,
                &env.io,
                repositories,
            )
            .await
        };
        self.import_add = Some(self.spawn_op(future));
        self.dialog = Some(PackagesDialog::Import(ImportDialog::Adding));
    }

    /// The repositories export (the old `exportRepositories` mutation):
    /// the save dialog runs on the view, the write on the screen.
    pub fn start_export_repositories(&mut self) {
        self.push_effect(PackagesEffect::Pick(PickKind::ExportRepositories));
    }

    // ------------------------------------------------------------------
    // user-packages tab
    // ------------------------------------------------------------------

    /// The add-package button (the old `addUserPackageWithPicker`): the
    /// folder picker runs on the view.
    pub fn start_add_user_packages(&mut self) {
        self.push_effect(PackagesEffect::Pick(PickKind::AddUserPackages));
    }

    /// Opens the remove-package confirmation (the old inline `<Dialog>`).
    pub fn open_remove_user_package(&mut self, display_name: String, path: String) {
        self.dialog = Some(PackagesDialog::RemoveUserPackage(RemoveUserPackageDialog {
            display_name,
            path,
        }));
    }

    /// The remove-package confirmation's button (the old `DialogClose` +
    /// `remove`): no success toast; the settle invalidates the query.
    pub fn confirm_remove_user_package(&mut self) {
        let Some(PackagesDialog::RemoveUserPackage(dialog)) = self.dialog.take() else {
            return;
        };
        self.local.removing = Some(dialog.path.clone());
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::packages::remove_user_packages(
                &env.settings,
                &env.packages,
                &env.io,
                &dialog.path,
            )
            .await
        };
        self.remove_user_pkg = Some(self.spawn_op(future));
    }

    // ------------------------------------------------------------------
    // templates tab
    // ------------------------------------------------------------------

    pub(crate) fn template_busy(&self) -> bool {
        self.favorite.is_some() || self.remove_template.is_some() || self.creation_load.is_some()
    }

    /// The favorite star's toggle (the old `setTemplateFavorite` mutation):
    /// the optimistic cache update flips the loaded list, the failure
    /// restores it and throws.
    pub fn toggle_favorite(&mut self, id: String, favorite: bool) {
        let Some(data) = self.creation.data_mut() else {
            return;
        };
        self.favorite_rollback = Some(data.favorite_templates().to_vec());
        let next = templates::favorite_list_after(data.favorite_templates(), &id, favorite);
        *data.favorite_templates_mut() = next;
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::templates::set_template_favorite(&env.config, &id, favorite)
                .await
        };
        self.favorite = Some(self.spawn_op(future));
    }

    /// Opens the remove-template confirmation (the old
    /// `RemoveTemplateConfirmDialog`).
    pub fn open_remove_template(&mut self, display_name: String, id: String) {
        self.dialog = Some(PackagesDialog::RemoveTemplate(RemoveTemplateDialog {
            display_name,
            id,
        }));
    }

    /// The remove-template confirmation's delete (the old `deleteButton` +
    /// `removeTemplate`): success toasts, the failure throws, the `finally`
    /// invalidates either way.
    pub fn confirm_remove_template(&mut self) {
        let Some(PackagesDialog::RemoveTemplate(dialog)) = self.dialog.take() else {
            return;
        };
        let templates = Arc::clone(&self.templates);
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::templates::remove_template(&templates, &env.io, &dialog.id)
                .await
        };
        self.remove_template = Some(self.spawn_op(future));
    }

    /// The template export menu item (the old `environmentExportTemplate`):
    /// prepare the export, then the save dialog runs on the view.
    pub fn start_export_template(&mut self, id: String) {
        let prepared = alcom_core::operations::templates::prepare_template_export(
            &self.templates,
            &self.env.io,
            &id,
        );
        match prepared {
            Ok((display_name, source_path)) => {
                self.export_template_ctx = Some((id, source_path));
                self.push_effect(PackagesEffect::Pick(PickKind::ExportTemplate {
                    display_name,
                }));
            }
            Err(err) => self.push_effect(PackagesEffect::Thrown(err)),
        }
    }

    /// The import-template menu item (the old `importTemplates`): the file
    /// picker runs on the view.
    pub fn start_import_templates(&mut self) {
        self.push_effect(PackagesEffect::Pick(PickKind::ImportTemplates));
    }

    /// Toggles one override row's checkbox (the old `AskOverride`'s
    /// per-row `Checkbox`).
    pub fn toggle_override(&mut self, index: usize) {
        let Some(PackagesDialog::ImportOverride(dialog)) = self.dialog.as_mut() else {
            return;
        };
        match dialog.checked.iter().position(|x| *x == index) {
            Some(position) => {
                dialog.checked.remove(position);
            }
            None => dialog.checked.push(index),
        }
    }

    /// The override dialog's button (the old `AskOverride`'s close +
    /// `processResult`'s tail): an empty selection skips the backend and
    /// toasts the imported count; otherwise the override runs and the
    /// toast adds its count.
    pub fn confirm_import_override(&mut self) {
        let Some(PackagesDialog::ImportOverride(dialog)) = self.dialog.take() else {
            return;
        };
        let checked: Vec<TauriImportDuplicated> = dialog
            .checked
            .iter()
            .filter_map(|index| dialog.duplicates.get(*index).cloned())
            .collect();
        self.override_imported_base = Some(dialog.imported);
        if checked.is_empty() {
            // The old `overrides.length === 0` branch: skip the backend.
            self.push_toast(
                ToastKind::Success,
                "templates:toast:imported n templates",
                Values::new().count(dialog.imported as i64),
            );
            return;
        }
        let env = self.env.clone();
        let future = async move {
            alcom_core::operations::templates::import_template_override(&env.io, checked).await
        };
        self.import_override = Some(self.spawn_op(future));
    }

    /// The vcc template's open-folder menu item (the old `openTemplate`):
    /// a missing source path throws the old bug message.
    pub fn open_template_directory(&mut self, source_path: Option<&str>) {
        let Some(source_path) = source_path else {
            self.push_effect(PackagesEffect::Thrown(RustError::unrecoverable_str(
                "VCC Template path not found (bug(",
            )));
            return;
        };
        if let Err(err) = alcom_core::os::open_that(source_path) {
            log::error!("failed to open {source_path}: {err}");
            self.push_effect(PackagesEffect::Thrown(RustError::from(err)));
        }
    }

    /// The template editor seam (the old `TemplateEditor` dialog): the
    /// ticket's scope carries the list, favorites, import and export; the
    /// editor needs the autocomplete combobox kit. The clicks are logged
    /// (the ticket report routes the follow-up).
    pub fn template_editor_seam(&mut self, action: &'static str, id: &str) {
        log::info!("template editor seam: {action} {id} (ticket #017 residual)");
    }

    // ------------------------------------------------------------------
    // picker feedback
    // ------------------------------------------------------------------

    /// The view's picker results, fed back per kind (the old commands'
    /// dialog legs).
    pub fn picked(&mut self, kind: PickKind, paths: Vec<PathBuf>) {
        match kind {
            PickKind::ImportRepositories if self.sources.native => {
                if !paths.is_empty()
                    && matches!(
                        self.dialog,
                        Some(PackagesDialog::Import(ImportDialog::ConfirmingList { .. }))
                    )
                {
                    self.read_repository_files(paths);
                }
            }
            PickKind::ImportRepositories => {
                let Some(path) = paths.into_iter().next() else {
                    // The old `NoFilePicked`: no-op.
                    return;
                };
                match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        let parsed =
                            alcom_core::operations::packages::parse_repositories_file(&content);
                        self.dialog = Some(PackagesDialog::Import(ImportDialog::ConfirmingList {
                            parsed,
                        }));
                    }
                    Err(err) => {
                        self.push_effect(PackagesEffect::Thrown(RustError::from(err)));
                    }
                }
            }
            PickKind::SavePreview(content) => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                self.export_repos = Some(self.spawn_op(async move {
                    std::fs::write(path, content)?;
                    Ok(())
                }));
            }
            PickKind::ExportRepositories => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let env = self.env.clone();
                let future = async move {
                    alcom_core::operations::packages::export_repositories(
                        &env.settings,
                        &env.io,
                        &path,
                    )
                    .await
                };
                self.export_repos = Some(self.spawn_op(future));
            }
            PickKind::ImportTemplates => {
                if paths.is_empty() {
                    return;
                }
                let env = self.env.clone();
                let future = async move {
                    // `import_templates` reports per-file problems in its
                    // result; only an unrecoverable failure throws.
                    Ok(alcom_core::templates::import_templates(&env.io, &paths).await)
                };
                self.import_template = Some(self.spawn_op(future));
            }
            PickKind::AddUserPackages => {
                if paths.is_empty() {
                    // The old `NoFolderSelected`: no-op.
                    return;
                }
                if self.local.native {
                    if self.tab == PackagesTab::UserPackages {
                        self.inspect_user_packages(paths);
                    }
                } else {
                    self.add_folders(
                        paths
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect(),
                    );
                }
            }
            PickKind::ExportTemplate { .. } => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let Some((id, source)) = self.export_template_ctx.take() else {
                    return;
                };
                let future = async move {
                    alcom_core::operations::templates::export_template_file(&source, &path, &id)
                        .await
                };
                self.export_template = Some(self.spawn_op(future));
            }
        }
    }

    // ------------------------------------------------------------------
    // drain
    // ------------------------------------------------------------------

    /// Drains the operation channels into effects and state updates (the
    /// root view calls it per frame, like the settings screen's drain).
    pub fn drain(&mut self) -> Vec<PackagesEffect> {
        let mut effects = std::mem::take(&mut self.pending_effects);

        // The three queries.
        match poll_slot(&mut self.repos_load) {
            Drained::Finished(Ok(info)) => self.repos = TabLoad::Loaded(info),
            Drained::Finished(Err(err)) => {
                self.repos = TabLoad::Failed(crate::thrown_error::message(&err));
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }
        match poll_slot(&mut self.user_packages_load) {
            Drained::Finished(Ok(packages)) => self.user_packages = TabLoad::Loaded(packages),
            Drained::Finished(Err(err)) => {
                self.user_packages = TabLoad::Failed(crate::thrown_error::message(&err));
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }
        match poll_slot(&mut self.creation_load) {
            Drained::Finished(Ok(info)) => self.creation = TabLoad::Loaded(info),
            Drained::Finished(Err(err)) => {
                self.creation = TabLoad::Failed(crate::thrown_error::message(&err));
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }

        // Reload settings after both successful and rejected mutations.
        let visibility = poll_slot(&mut self.visibility);
        let reorder = poll_slot(&mut self.reorder);
        for outcome in [visibility, reorder] {
            match outcome {
                Drained::Finished(Ok(())) => self.reload_tab(PackagesTab::Repositories),
                Drained::Finished(Err(err)) => {
                    effects.push(PackagesEffect::Thrown(err));
                    self.reload_tab(PackagesTab::Repositories);
                }
                _ => {}
            }
        }

        // The remove-repository: the failure throws (the old mutation's
        // `onError`), the settle invalidates.
        match poll_slot(&mut self.remove_repo) {
            Drained::Finished(Ok(())) => self.reload_tab(PackagesTab::Repositories),
            Drained::Finished(Err(err)) => {
                effects.push(PackagesEffect::Thrown(err));
                self.reload_tab(PackagesTab::Repositories);
            }
            _ => {}
        }

        // The add-repository download: the outcome steps the dialog (the
        // old `addRepositoryImpl`'s switch); a late outcome after the
        // dialog closed is dropped (the old cancel left the command
        // running but nothing handled its result).
        match poll_slot(&mut self.add_download) {
            Drained::Finished(Ok(info)) => {
                let downloading = matches!(
                    self.dialog,
                    Some(PackagesDialog::AddRepository(
                        AddRepositoryDialog::Downloading
                    ))
                );
                if downloading {
                    match repositories::add_repository_step(&info) {
                        repositories::AddRepositoryStep::Toast { key, values: vars } => {
                            let mut values = Values::new();
                            for (name, value) in vars {
                                values = values.var(name, value);
                            }
                            effects.push(PackagesEffect::Toast {
                                kind: ToastKind::Error,
                                key,
                                values,
                            });
                            if self.sources.native {
                                self.edit_repository();
                            } else {
                                self.dialog = None;
                            }
                        }
                        repositories::AddRepositoryStep::Duplicated {
                            reason,
                            duplicated_name,
                        } => {
                            self.dialog = Some(PackagesDialog::AddRepository(
                                AddRepositoryDialog::Duplicated {
                                    reason,
                                    duplicated_name,
                                },
                            ));
                        }
                        repositories::AddRepositoryStep::Confirming => {
                            let (url, headers) = self.add_download_ctx.take().unwrap_or_default();
                            let downloaded = match info {
                                TauriDownloadRepository::Success { value } => value,
                                _ => unreachable!("the step mapped Success to Confirming"),
                            };
                            self.dialog = Some(PackagesDialog::AddRepository(
                                AddRepositoryDialog::Confirming {
                                    info: downloaded,
                                    url,
                                    headers,
                                },
                            ));
                        }
                    }
                }
            }
            Drained::Finished(Err(err)) => {
                let downloading = matches!(
                    self.dialog,
                    Some(PackagesDialog::AddRepository(
                        AddRepositoryDialog::Downloading
                    ))
                );
                if downloading {
                    effects.push(PackagesEffect::Thrown(err));
                    if self.sources.native {
                        self.edit_repository();
                    } else {
                        self.dialog = None;
                    }
                }
            }
            _ => {}
        }

        // Reload on success and surface errors through the shared toast handler.
        match poll_slot(&mut self.add_confirm) {
            Drained::Finished(Ok(())) => {
                self.push_toast(
                    ToastKind::Success,
                    "vpm repositories:toast:repository added",
                    Values::new(),
                );
                self.after_source_added();
            }
            Drained::Finished(Err(err)) => {
                self.sources.adding = None;
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }

        // The import download: progress feeds the dialog; the outcome
        // replaces it; the failure closes the dialog and throws (the old
        // `using` scope disposed the dialog on the rejection).
        match poll_slot(&mut self.import_download) {
            Drained::Progress(downloaded) => {
                // The old `setDownloaded` state; later events win.
                let updating = matches!(
                    self.dialog,
                    Some(PackagesDialog::Import(ImportDialog::Downloading { .. }))
                );
                if updating {
                    let total = match self.dialog.as_mut() {
                        Some(PackagesDialog::Import(ImportDialog::Downloading {
                            total, ..
                        })) => *total,
                        _ => 0,
                    };
                    self.dialog = Some(PackagesDialog::Import(ImportDialog::Downloading {
                        downloaded: (downloaded + 1).min(total),
                        total,
                    }));
                }
            }
            Drained::Finished(Ok(pairs)) => {
                let importing = matches!(
                    self.dialog,
                    Some(PackagesDialog::Import(ImportDialog::Downloading { .. }))
                );
                if importing {
                    self.dialog = Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                        pairs,
                        open: None,
                    }));
                }
            }
            Drained::Finished(Err(err)) => {
                let importing = matches!(
                    self.dialog,
                    Some(PackagesDialog::Import(ImportDialog::Downloading { .. }))
                );
                if importing {
                    effects.push(PackagesEffect::Thrown(err));
                    self.dialog = None;
                }
            }
            _ => {}
        }

        // The post-confirm import add: success toasts, closes and
        // invalidates; the failure closes and throws.
        match poll_slot(&mut self.import_add) {
            Drained::Finished(Ok(())) => {
                self.push_toast(
                    ToastKind::Success,
                    "vpm repositories:toast:repository added",
                    Values::new(),
                );
                self.dialog = None;
                self.after_source_added();
            }
            Drained::Finished(Err(err)) => {
                self.sources.adding = None;
                effects.push(PackagesEffect::Thrown(err));
                self.dialog = None;
                self.clear_review();
                self.reload_tab(PackagesTab::Repositories);
            }
            _ => {}
        }

        // The repositories export: silent on success, throws on failure
        // (the old mutation's `onError`).
        match poll_slot(&mut self.export_repos) {
            Drained::Finished(Ok(())) => self.clear_review(),
            Drained::Finished(Err(err)) => effects.push(PackagesEffect::Thrown(err)),
            _ => {}
        }

        // The user-package add: the outcome maps to the old toast switch;
        // a successful add invalidates.
        match poll_slot(&mut self.add_user_pkg) {
            Drained::Finished(Ok(outcome)) => {
                if let Some((kind, key)) = user_packages::add_outcome_toast(outcome) {
                    self.push_toast(kind, key, Values::new());
                }
                let added = self.local.adding.take();
                if user_packages::add_invalidates(outcome) {
                    if self.tab == PackagesTab::UserPackages && self.local.native {
                        self.set_search(String::new());
                        self.local.filter = local::Filter::All;
                        self.local.expanded = added;
                        self.local.reveal =
                            Some(gpui::ScrollAnchor::for_handle(self.local.scroll.clone()));
                    }
                    self.reload_tab(PackagesTab::UserPackages);
                }
            }
            Drained::Finished(Err(err)) => {
                self.local.adding = None;
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }

        if let Drained::Finished(result) = poll_slot(&mut self.remove_user_pkg) {
            let removed = self.local.removing.take();
            if let Err(err) = result {
                effects.push(PackagesEffect::Thrown(err));
            } else if self.local.expanded == removed {
                self.local.expanded = None;
            }
            self.reload_tab(PackagesTab::UserPackages);
        }

        // The template remove: success toasts; the failure throws; the
        // `finally` invalidates either way.
        match poll_slot(&mut self.remove_template) {
            Drained::Finished(Ok(())) => {
                self.push_toast(ToastKind::Success, "templates:toast:removed", Values::new());
                self.reload_tab(PackagesTab::Templates);
            }
            Drained::Finished(Err(err)) => {
                effects.push(PackagesEffect::Thrown(err));
                self.reload_tab(PackagesTab::Templates);
            }
            _ => {}
        }

        // The favorite toggle: the optimistic update stands on success
        // (the old mutation has no `onSettled`); the failure restores and
        // throws.
        match poll_slot(&mut self.favorite) {
            Drained::Finished(Ok(())) => {
                self.favorite_rollback = None;
            }
            Drained::Finished(Err(err)) => {
                if let Some(rollback) = self.favorite_rollback.take()
                    && let Some(data) = self.creation.data_mut()
                {
                    *data.favorite_templates_mut() = rollback;
                }
                effects.push(PackagesEffect::Thrown(err));
            }
            _ => {}
        }

        // The template export's copy: silent on success, throws on failure.
        if let Drained::Finished(Err(err)) = poll_slot(&mut self.export_template) {
            effects.push(PackagesEffect::Thrown(err));
        }

        // The template import (the old `processResult`): the invalidate
        // runs first; without duplicates the toast follows, with them the
        // override dialog opens.
        match poll_slot(&mut self.import_template) {
            Drained::Finished(Ok(result)) => {
                self.reload_tab(PackagesTab::Templates);
                if result.duplicates.is_empty() {
                    self.push_toast(
                        ToastKind::Success,
                        "templates:toast:imported n templates",
                        Values::new().count(result.imported as i64),
                    );
                } else {
                    let imported = result.imported;
                    let checked = (0..result.duplicates.len()).collect();
                    self.dialog = Some(PackagesDialog::ImportOverride(ImportOverrideDialog {
                        duplicates: result.duplicates,
                        checked,
                        imported,
                    }));
                }
            }
            Drained::Finished(Err(err)) => effects.push(PackagesEffect::Thrown(err)),
            _ => {}
        }

        // The override run: the settle invalidates and toasts the total
        // (the old `processResult`'s tail).
        match poll_slot(&mut self.import_override) {
            Drained::Finished(Ok(overridden)) => {
                self.reload_tab(PackagesTab::Templates);
                if let Some(base) = self.override_imported_base.take() {
                    self.push_toast(
                        ToastKind::Success,
                        "templates:toast:imported n templates",
                        Values::new().count(templates::imported_count_after_override(
                            base, overridden,
                        ) as i64),
                    );
                }
            }
            Drained::Finished(Err(err)) => effects.push(PackagesEffect::Thrown(err)),
            _ => {}
        }

        effects
    }
}
