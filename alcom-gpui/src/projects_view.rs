/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Project library, navigation, and project workflows. The native workspace
//! lives in [`library`]. The original list remains available to interaction tests.
//!
//! The list flows through [`alcom_core::operations::projects::get_projects`];
//! view-mode/sorting changes persist through the GUI config and favorites
//! through the core. The dev language switcher
//! (Ctrl+L / Cmd+L, Shift reverses) cycles like the old UI's and persists
//! through the GUI config.

mod library;
mod updates;

pub(crate) use library::LegacyMigration;

use crate::{
    app::{AppEnv, spawn_foreground},
    background::{CancelToken, TaskEvent, spawn_task},
    cli, deep_links,
    i18n::{Language, LocaleSet, Values},
    logs::LogScreen,
    manage::{
        render, standalone,
        view::{ManageEffect, ManageScreen},
    },
    packages::{AddRepositoryDialog, PackagesDialog, PackagesEffect, PackagesScreen, PackagesTab},
    picker::{PickerOutcome, keep_paths, parse_picker_outcome, prompt_and_parse, validated_dirs},
    projects::{
        create::{self, CreatePhase},
        dialogs::{self, ProjectDialog},
        grid,
        icons::{Icon, svg_bytes},
        listing, mismatch, row_actions,
        search_field::{self, FocusedFieldElement},
        shell, table,
        unity::{self, UnityStatusInfo},
        unity_dependency::{
            DependencyStep, UnityDependencyDialogState, UnityDependencyOrigin, install_rosetta,
            save_libxml2_deb_package, save_libxml2_rpm_package, set_libxml2_missing_action,
        },
    },
    settings::{SettingsDialog, SettingsScreen},
    settings_surface::{PickKind, SettingsData, SettingsSurface, SettingsSurfaceEffect},
    setup::{SetupPage, SetupScreen},
    theme::{Theme, ThemeMode, ThemeState, observe_appearance},
    thrown_error::ThrownError,
    updater::{
        UpdateFlow, UpdaterService,
        view::{UpdateDialogCallbacks, update_dialog_content, update_dialog_title},
    },
    view_actions::{on_view_action, on_view_open_change},
    widgets::{
        BoolAction, WindowAction,
        button::{Button, ButtonIcon, ButtonSize, ButtonVariant, ghost_hover_bg, split_pair},
        context_menu::ContextMenu,
        dialog::Dialog,
        dropdown::{
            MenuItem, anchored_menu_below, menu_callbacks, menu_panel, nav_disabled_mask,
            trigger_keydown,
        },
        tinted_shadow,
        toast::{ToastData, ToastKind, ToastStack},
    },
};
use alcom_core::config::Libxml2MissingAction;
use alcom_core::error::RustError;
use alcom_core::logging::{LogEntry, LogLevel};
use alcom_core::operations::project::{
    clear_display_name, get_custom_unity_args, get_unity_path, set_custom_unity_args,
    set_display_name, set_unity_path,
};
use alcom_core::operations::projects::{
    AddProjectsOutcome, ProjectListListener, TauriCopyProjectProgress, TauriCreateProjectResult,
    TauriProject, TauriProjectCreationInformation, TauriProjects, TauriRemoveProjectResult,
    TauriUpdatedRealProjectInfo, add_projects_from_paths, copy_project, create_project,
    fix_project_list_mismatch, get_project_creation_information, get_projects, remove_project,
    set_favorite_project,
};
use alcom_core::operations::settings::{
    TauriUnityVersions, get_default_unity_arguments, get_unity_versions,
};
use alcom_core::os;
use alcom_core::project_name::check_project_name;
use alcom_core::state::TemplatesState;
use alcom_core::unity_dependency::{MissingUnityDependency, libxml2::Libxml2Solution};
use gpui::{
    Bounds, Context, Div, ElementId, EntityInputHandler, FocusHandle, FontWeight, Hsla,
    IntoElement, ParentElement, PathPromptOptions, Pixels, Point, Render, SharedString, Stateful,
    Styled, Subscription, TextRun, UTF16Selection, Window, WindowAppearance, div,
    linear_color_stop, linear_gradient, prelude::*, px, svg,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

gpui::actions!(
    projects,
    [
        RefreshProjects,
        CycleLanguageNext,
        CycleLanguagePrevious,
        FocusSearch
    ]
);

/// Fixed window and project state for the list interaction tests.
#[cfg(test)]
pub struct CaptureSeed {
    /// The theme mode the seed pins.
    pub theme: ThemeMode,
    /// The view mode (`"List"`/`"Grid"`).
    pub view_mode: String,
    /// The sorting config string.
    pub sorting: String,
    /// The frozen clock in milliseconds since the Unix epoch.
    pub now_ms: i64,
    /// The app version string the sidebar shows.
    pub app_version: String,
}

/// The state of the projects list on screen.
#[derive(Debug)]
pub enum ProjectListState {
    /// Nothing loaded yet (before the first refresh completes).
    NotLoaded,
    /// A refresh is in flight.
    Loading,
    /// Loaded successfully through the core operations.
    Loaded(TauriProjects),
    /// The last refresh failed.
    Failed(String),
}

/// A background project-list sync event — the old GUI's
/// `projects-update-in-progress` and `projects-updated` frontend events.
pub(crate) enum ListEvent {
    /// The sync started (`true`) or finished (`false`): the old
    /// `useProjectUpdateInProgress` value feeding the row `loading` state.
    InProgress(bool),
    /// One project's real information was refreshed by the sync.
    Updated(TauriUpdatedRealProjectInfo),
}

/// The core's project-list listener: forwards the sync events through a
/// channel; the view drains it on the main thread (ticket #013).
struct ViewListListener {
    tx: tokio::sync::mpsc::UnboundedSender<ListEvent>,
}

impl ProjectListListener for ViewListListener {
    fn update_in_progress(&self, in_progress: bool) {
        let _ = self.tx.send(ListEvent::InProgress(in_progress));
    }

    fn project_updated(&self, project: TauriUpdatedRealProjectInfo) {
        let _ = self.tx.send(ListEvent::Updated(project));
    }
}

/// The text field the keystrokes route to (ticket #013): the search
/// field, or the open dialog's focused text field.
enum InputTarget {
    /// The header's search query.
    Search,
    /// The manage screen's search query (ticket #014).
    ManageSearch,
    /// The log screen's search query (ticket #018).
    LogSearch,
    SettingsSearch,
    /// The set-display-name dialog's input.
    RenameName,
    /// The copy dialog's name input.
    CopyName,
    /// The create dialog's name input (ticket #031).
    CreateName,
    TemplateField,
    /// The launch-options dialog's argument input `index` (ticket #029).
    LaunchOptionArg(usize),
    /// The settings launch-arguments dialog's input `index`.
    SettingsLaunchArg(usize),
    /// The settings env-vars dialog's name input `index`.
    SettingsEnvName(usize),
    /// The settings env-vars dialog's value input `index`.
    SettingsEnvValue(usize),
    /// The packages screen's search query (ticket #017).
    PackagesSearch,
    PackagesImportText,
    /// The add-repository dialog's url field.
    PackagesAddUrl,
    /// The add-repository dialog's header-name input `index`.
    PackagesAddHeaderName(usize),
    /// The add-repository dialog's header-value input `index`.
    PackagesAddHeaderValue(usize),
}

/// The root view: the projects-list screen (shell, navbar, list, dialogs).
pub struct ProjectsView {
    env: AppEnv,
    listener: Arc<ViewListListener>,
    /// The listener's receiver half, drained by a task started with the
    /// first refresh (ticket #013).
    listener_rx: Option<tokio::sync::mpsc::UnboundedReceiver<ListEvent>>,
    /// Whether the listener-drain task has started.
    listener_started: bool,
    state: ProjectListState,
    incoming: deep_links::Inbox,
    /// The UI language (ticket #011): initialized from the persisted GUI
    /// config, cycled by the dev switcher bindings.
    language: Language,
    /// Serialize favorite changes and list reads in input order. A refresh
    /// immediately after a click must see the saved value.
    project_list_job: Option<tokio::sync::oneshot::Receiver<()>>,
    /// Completion of the most recently queued preference write.
    preference_write: Option<tokio::sync::oneshot::Receiver<()>>,
    /// The theme state (ticket #010): the mode from the persisted config,
    /// the OS appearance observed for `system`.
    theme_state: ThemeState,
    /// The OS-appearance observation subscription (kept alive).
    appearance_sub: Option<Subscription>,
    /// The view mode, persisted in the GUI config.
    view_mode: listing::ViewMode,
    /// The sorting choice, persisted in the GUI config.
    sorting: listing::Sorting,
    /// The search query filtering the visible projects.
    search_query: String,
    library: library::Library,
    /// The clock (milliseconds since the Unix epoch) the date columns
    /// render against; set from the capture seed, wall clock at runtime.
    now_ms: i64,
    /// The app version the sidebar shows.
    app_version: String,
    /// The mismatch dialog's open state: `None` undecided (auto-open while
    /// a mismatch exists), `Some(bool)` decided (the old UI's
    /// `useState<boolean | null>`).
    mismatch_open: Option<bool>,
    /// The mismatch dialog's keep set (the old UI's `keepProjects`).
    pub(crate) keep_projects: Vec<String>,
    /// The open row context menu: project path + anchor position.
    open_menu: Option<(String, Option<Point<Pixels>>)>,
    /// The create-button chevron menu's open state (ticket #031 — the old
    /// `DropdownMenu` around the `divide-x` pair).
    create_menu_open: bool,
    /// The grid-sorting select's menu open state — the single-open
    /// coordinator (the old radix menus dismiss each other) keeps it and
    /// the chevron/row menus mutually exclusive.
    grid_sort_menu_open: bool,
    /// One focus handle per chevron-menu item.
    create_menu_handles: Vec<FocusHandle>,
    /// The chevron trigger's focus handle (lazy) — the menu restores focus
    /// to it on close (radix's `onCloseAutoFocus`).
    create_trigger_fh: Option<FocusHandle>,
    /// The search field's focus handle (lazy).
    search_fh: Option<FocusHandle>,
    /// One focus handle per row-menu item — the menu panel indexes them.
    menu_handles: Vec<FocusHandle>,
    /// One focus handle per grid-sorting select option.
    select_handles: Vec<FocusHandle>,
    /// A background refresh is in flight — the old react-query
    /// `isFetching`: the loaded list stays visible and dims.
    refreshing: bool,
    /// The background project-list sync is in progress — the old
    /// `useProjectUpdateInProgress`; only the header's refresh feedback
    /// ORs it in, the rows receive `isFetching` alone.
    in_progress: bool,
    /// The interaction dialog the screen shows (ticket #013).
    pub(crate) dialog: Option<ProjectDialog>,
    /// The update dialog's flow state over the current route (the old
    /// UI's global dialog host; ticket #020's parity gap).
    pub(crate) update_dialog: Option<UpdateFlow>,
    /// The sidebar chip's render condition — the old query's
    /// `availableUpdate.data` (`SideBar.tsx:118`): `Some(latest_version)`
    /// renders the "Update ALCOM" chip, `None` keeps it away.
    available_update: Option<String>,
    /// The old dialog's autoFocus equivalent: the next render focuses the
    /// update dialog's Dismiss handle (radix auto-focuses the first
    /// focusable element; the baseline shows its ring).
    pending_update_dialog_focus: bool,
    /// The Dismiss button's focus handle (created on first render).
    update_dialog_dismiss_fh: Option<FocusHandle>,
    /// The shared updater service (the old GUI's managed `UpdaterState`):
    /// one instance keeps the versioned slot alive between the check
    /// that fills it and the install that takes it.
    updater_service: Arc<UpdaterService>,
    updates: updates::Session,
    /// The dialog text input's focus handle (the rename/copy name fields).
    dialog_field_fh: Option<FocusHandle>,
    /// One focus handle per argument row of the launch-options dialog
    /// (ticket #029); resized to the displayed list on each render.
    launch_options_fhs: Vec<FocusHandle>,
    /// One project's Unity status, polled while the list is loaded.
    unity_statuses: HashMap<String, UnityStatusInfo>,
    /// Whether the Unity status poll task is running.
    unity_poll_active: bool,
    /// The Unity launch flow in progress — the open-unity dialogs' shared
    /// state (the resolved installations and the project's saved selection).
    unity_flow: Option<unity::UnityFlow>,
    /// Bumped on every copy-name change; the debounced check re-checks it
    /// so a stale check never lands (the old 500ms debounce generation).
    copy_check_generation: u32,
    /// Bumped on every create-name change; the create dialog's debounced
    /// check re-checks it so a stale check never lands (ticket #031).
    create_check_generation: u32,
    /// The toasts on screen (the old react-toastify queue).
    toasts: Vec<ToastData>,
    /// The next toast's id.
    next_toast_id: usize,
    /// One focus handle per toast.
    toast_handles: Vec<FocusHandle>,
    /// The Open Unity double-click guard's per-project deadlines — the old
    /// `PreventDoubleClick`'s 1000ms, scoped to each row's button.
    open_unity_guard: HashMap<String, Instant>,
    /// The old dialog's `autoFocus` flag: the next render focuses the
    /// dialog text field's handle.
    pending_field_focus: bool,
    /// The manage screen when open (ticket #014): the projects page swaps
    /// its header and body for the package-list page.
    pub(crate) manage: Option<ManageScreen>,
    /// The settings screen (ticket #016): `Some` while the settings route is
    /// open.
    pub(crate) settings: Option<SettingsScreen>,
    /// The packages screen (ticket #017): `Some` while the packages route
    /// is open.
    pub(crate) packages: Option<PackagesScreen>,
    /// The setup wizard (ticket #018): `Some` while the startup routing
    /// opened the wizard — the exclusive root replaces the whole shell.
    pub(crate) setup: Option<SetupScreen>,
    /// The log viewer (ticket #018): `Some` while the `/log` route is
    /// open; the page swaps its navbar and body.
    pub(crate) logs: Option<LogScreen>,
}

impl ProjectsView {
    pub fn new(env: AppEnv) -> Self {
        let (listener_tx, listener_rx) = tokio::sync::mpsc::unbounded_channel();
        let (language_code, theme_setting, view_mode, sorting, gui_compact) = {
            let config = env.config.get();
            (
                config.language.clone(),
                config.theme.clone(),
                listing::ViewMode::from_config(&config.project_view_mode),
                listing::parse_sorting(&config.project_sorting),
                config.gui_compact,
            )
        };

        // Startup routing (the old `start.rs::open_main`): the Unity-page
        // migration persists before the window exists, then the wizard
        // opens on the first unfinished page — or nothing (the projects
        // list) when every page is finished. The old code aborts startup
        // when the migration's save fails; here the failure only loses
        // the persistence (the routing uses the migrated flags either
        // way).
        let setup = {
            let config = env.config.clone();
            let current = config.get();
            let progress = current.setup_process_progress;
            if current.setup_wizard_progress.is_none()
                && SetupPage::migrate_setup_process_progress(progress) != progress
            {
                let migrated = env.tokio.block_on(async {
                    let mut guard = config.load_mut().await?;
                    guard.setup_process_progress |= SetupPage::Unity.as_flag();
                    guard.save().await
                });
                if let Err(err) = migrated {
                    log::error!("the setup-progress migration failed: {err}");
                }
            }
            let vpm_home_folder = env.io.resolve(Path::new("")).to_string_lossy().into_owned();
            let global = crate::settings_surface::global_info(&vpm_home_folder);
            SetupScreen::startup(env.clone(), global)
        };

        let updater_service = Arc::new(UpdaterService::from_app_env(&env));
        let library =
            library::Library::new(env.config.get().project_library.clone().unwrap_or_default());
        Self {
            library,
            language: Language::language_for_code(&language_code),
            theme_state: ThemeState::new(
                ThemeMode::parse(&theme_setting),
                WindowAppearance::Light,
                gui_compact,
            ),
            view_mode,
            sorting,
            env,
            listener: Arc::new(ViewListListener { tx: listener_tx }),
            listener_rx: Some(listener_rx),
            listener_started: false,
            state: ProjectListState::NotLoaded,
            incoming: Default::default(),
            preference_write: None,
            project_list_job: None,
            appearance_sub: None,
            search_query: String::new(),
            now_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or_default(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            mismatch_open: None,
            keep_projects: Vec::new(),
            open_menu: None,
            create_menu_open: false,
            grid_sort_menu_open: false,
            create_menu_handles: Vec::new(),
            create_trigger_fh: None,
            search_fh: None,
            menu_handles: Vec::new(),
            select_handles: Vec::new(),
            refreshing: false,
            in_progress: false,
            dialog: None,
            update_dialog: None,
            available_update: None,
            pending_update_dialog_focus: false,
            update_dialog_dismiss_fh: None,
            updater_service,
            updates: Default::default(),
            dialog_field_fh: None,
            launch_options_fhs: Vec::new(),
            unity_statuses: HashMap::new(),
            unity_poll_active: false,
            unity_flow: None,
            copy_check_generation: 0,
            create_check_generation: 0,
            toasts: Vec::new(),
            next_toast_id: 0,
            toast_handles: Vec::new(),
            open_unity_guard: HashMap::new(),
            pending_field_focus: false,
            manage: None,
            settings: None,
            packages: None,
            setup,
            logs: None,
        }
    }

    /// Show the original list with a fixed clock and project state.
    #[cfg(test)]
    pub(crate) fn seed_for_capture(&mut self, projects: TauriProjects, seed: CaptureSeed) {
        self.library.classic = true;
        self.state = ProjectListState::Loaded(projects);
        self.theme_state.set_mode(seed.theme);
        self.view_mode = listing::ViewMode::from_config(&seed.view_mode);
        self.sorting = listing::parse_sorting(&seed.sorting);
        self.now_ms = seed.now_ms;
        self.app_version = seed.app_version;
        self.search_query.clear();
        self.open_menu = None;
        self.mismatch_open = None;
        self.keep_projects.clear();
        self.refreshing = false;
        self.in_progress = false;
        self.dialog = None;
        self.dialog_field_fh = None;
        self.launch_options_fhs.clear();
        self.unity_statuses.clear();
        self.unity_flow = None;
        self.toasts.clear();
        self.open_unity_guard.clear();
        self.manage = None;
        self.settings = None;
        self.setup = None;
        self.logs = None;
        self.sync_mismatch_state();
    }

    /// Opens the manage screen for `project_path` (ticket #014): the old
    /// route `/projects/manage/?projectPath=…`. The screen starts its own
    /// four-query load.
    pub(crate) fn open_manage(&mut self, project_path: String, cx: &mut Context<Self>) {
        let env = self.env.clone();
        self.library.query_selected = false;
        self.library.select(project_path.clone());
        let mut manage = ManageScreen::new(project_path, env);
        manage.load(cx);
        self.close_transients();
        self.manage = Some(manage);
        cx.notify();
    }

    pub(crate) fn settings_form(&self) -> Option<&SettingsScreen> {
        self.settings
            .as_ref()
            .or_else(|| self.setup.as_ref().map(|wizard| &wizard.settings))
    }

    pub(crate) fn settings_form_mut(&mut self) -> Option<&mut SettingsScreen> {
        self.settings
            .as_mut()
            .or_else(|| self.setup.as_mut().map(|wizard| &mut wizard.settings))
    }

    /// Opens the settings screen (the old `/settings` route, ticket #016).
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        let global = self.settings_global_info();
        let mut screen = SettingsScreen::new(self.env.clone(), global);
        screen.load_on_open();
        self.close_transients();
        self.settings = Some(screen);
        cx.notify();
    }

    /// Opens the packages screen (the old `/packages` route, ticket #017).
    pub(crate) fn open_packages(&mut self, cx: &mut Context<Self>) {
        if self.packages.is_some() {
            return;
        }
        let screen = PackagesScreen::new(self.env.clone());
        self.close_transients();
        self.packages = Some(screen);
        cx.notify();
    }

    /// Opens the log viewer (the old `/log` route, ticket #018): the old
    /// route unmounts the page it replaced.
    pub(crate) fn open_logs(&mut self, cx: &mut Context<Self>) {
        if self.logs.is_some() {
            return;
        }
        let env = self.env.clone();
        self.close_transients();
        self.logs = Some(LogScreen::new(env));
        cx.notify();
    }

    /// Returns to the projects screen (the old `/` route — the sidebar's
    /// projects entry, SideBar.tsx:99-102): the old router unmounts the
    /// screen it replaced.
    pub(crate) fn open_projects(&mut self, cx: &mut Context<Self>) {
        if self.settings.is_none()
            && self.packages.is_none()
            && self.logs.is_none()
            && self.manage.is_none()
        {
            // Already on the projects screen — the old router's no-op.
            return;
        }
        self.close_transients();
        cx.notify();
    }

    /// The route change's unmount — the old router's semantics, unified
    /// (ticket #058): every screen closes and the projects page's
    /// transients — the menus, the interaction dialog, and the mismatch
    /// state — go with it. The five `open_*` transitions call this first;
    /// the four that open a screen install it right after — `open_projects`
    /// installs none (the projects page is what remains). The setup wizard
    /// is an exclusive root, never a route change's casualty.
    fn close_transients(&mut self) {
        self.library.editor_dialog = None;
        self.library.templates = Default::default();
        self.library.preferences = Default::default();
        self.library.query_selected = false;
        self.library.menu = None;
        self.manage = None;
        self.settings = None;
        self.packages = None;
        self.logs = None;
        self.dialog = None;
        self.open_menu = None;
        self.create_menu_open = false;
        self.grid_sort_menu_open = false;
        self.mismatch_open = None;
    }

    /// One live log entry (ticket #018): the old Providers' toast rules
    /// (`Error` toasts unless `gui_toast` is false; `Warn` toasts only
    /// when `gui_toast` is true), plus the old log page's append while
    /// the page is open.
    pub(crate) fn log_entry_event(&mut self, entry: LogEntry, cx: &mut Context<Self>) {
        match entry.level() {
            LogLevel::Error if entry.gui_toast().unwrap_or(true) => {
                let message = entry.message().to_string();
                self.push_toast(ToastKind::Error, message, cx);
            }
            LogLevel::Warn if entry.gui_toast().unwrap_or(false) => {
                let message = entry.message().to_string();
                self.push_toast(ToastKind::Warning, message, cx);
            }
            _ => {}
        }
        if let Some(logs) = self.logs.as_mut() {
            logs.append(entry);
        }
        cx.notify();
    }

    /// The setup wizard's exclusive root (ticket #018): the old
    /// `SetupLayout` (`h-screen grow overflow-hidden flex p-4`) over the
    /// body gradient, with the global toast stack — no sidebar, no navbar
    /// (the old `_setup/route.tsx` mounts neither; the app-level
    /// language-cycle shortcut still applies).
    fn render_setup_root(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = self.theme_state.theme();
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let locales = Arc::clone(&self.env.locales);
        let language = self.language;

        // The toast stack (the old react-toastify container): the kit
        // positions it bottom-right against the relative root.
        self.toast_handles
            .resize_with(self.toasts.len(), || cx.focus_handle());
        let weak_toasts = cx.entity().downgrade();
        let toast_stack = ToastStack::new(&self.toasts)
            .on_close(move |index, _window, app| {
                if let Some(view) = weak_toasts.upgrade() {
                    view.update(app, |view, cx| {
                        if index < view.toasts.len() {
                            view.toasts.remove(index);
                            cx.notify();
                        }
                    });
                }
            })
            .close_handles(&self.toast_handles)
            .build(theme);

        if !self.library.classic {
            return self
                .setup_body(window, cx)
                .on_drop(cx.listener(Self::drop_import_files))
                .children(self.render_update_dialog(theme, &locales, language, window, cx))
                .child(toast_stack.bottom(px(92.)));
        }
        // The caller only invokes this while the wizard is open.
        let screen = self
            .setup
            .as_mut()
            .expect("render_setup_root runs only while the wizard is open");
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            // The old body background: `linear-gradient(to bottom,
            // var(--background-start), var(--background-end))`.
            .bg(linear_gradient(
                180.0,
                linear_color_stop(Hsla::from(colors.background_start), 0.0),
                linear_color_stop(Hsla::from(colors.background_end), 1.0),
            ))
            .text_color(colors.foreground)
            // The dev language switcher (old UI: Ctrl+L / Cmd+L, Shift
            // reverses) — bound in `app::run`.
            .on_action(
                cx.listener(|this, _: &CycleLanguageNext, _window, cx| this.cycle_language(1, cx)),
            )
            .on_action(cx.listener(|this, _: &CycleLanguagePrevious, _window, cx| {
                this.cycle_language(-1, cx)
            }))
            .child(
                // The old `SetupLayout`: the padded flex row around the
                // wizard's centered card.
                div()
                    .flex_1()
                    .overflow_hidden()
                    .flex()
                    .p(spacing.sp_4)
                    .child(crate::setup::render::body(
                        window, screen, theme, &locales, language, cx,
                    )),
            )
            .children(self.render_update_dialog(theme, &locales, language, window, cx))
            .child(toast_stack)
    }

    /// The global info block the settings screen shows: built the way the
    /// shipping GUI builds it (`uri_custom_scheme.rs::global_info_json`),
    /// with the VPM home resolved from the environment io (the old
    /// `io.inner().resolve("")`).
    fn settings_global_info(&self) -> crate::settings_surface::SettingsGlobal {
        let vpm_home_folder = self
            .env
            .io
            .resolve(Path::new(""))
            .to_string_lossy()
            .into_owned();
        crate::settings_surface::global_info(&vpm_home_folder)
    }

    /// The native pickers (the old `environmentPick*` commands), shared by
    /// the settings screen and the setup wizard: unity and unity-hub pick
    /// one file, the default-path and backup-path picks one directory. A
    /// cancelled pick is a no-op; the outcome handling (including the
    /// logged picker failure — ticket #042) is [`Self::handle_path_pick`].
    fn pick_path(&mut self, kind: PickKind, cx: &mut Context<Self>) {
        let options = match kind {
            PickKind::Unity | PickKind::UnityHub => PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            },
            PickKind::ProjectDefaultPath | PickKind::ProjectBackupPath => PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: None,
            },
        };
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_view, cx| {
            let outcome = prompt_and_parse(cx, options, keep_paths).await;
            cx.update(|app| {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                view.update(app, |view, cx| view.handle_path_pick(kind, outcome, cx));
            });
        })
        .detach();
    }

    /// The pickers' outcome handling — the shared seam of the settings
    /// screen and the setup wizard. A cancelled pick is a no-op (the old
    /// `NoFolderSelected`); a picker failure is logged without a toast —
    /// #042's unified policy (old-UI evidence: picker.rs's module doc).
    fn handle_path_pick(
        &mut self,
        kind: PickKind,
        outcome: PickerOutcome<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            PickerOutcome::Selected(paths) => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                if let Some(screen) = self.settings_form_mut() {
                    screen.picked(kind, path);
                }
                cx.notify();
            }
            // The raw parse never yields an invalid selection.
            PickerOutcome::Cancelled | PickerOutcome::InvalidSelection => {}
            PickerOutcome::Failed(err) => {
                log::error!("the {kind:?} picker failed: {err}");
            }
        }
    }

    /// The packages screen's native pickers (the old tauri dialog
    /// commands): the two imports pick files, the user-package add picks
    /// folders, and the two exports run the save dialog seeded with their
    /// default file names. A cancelled pick is a no-op (the old
    /// `NoFilePicked`/`NoFolderSelected`); the outcome handling
    /// (including the logged picker failure — ticket #042) is
    /// [`Self::handle_packages_pick`].
    fn pick_packages(&mut self, kind: crate::packages::PickKind, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let options = match kind {
            crate::packages::PickKind::ImportRepositories => PathPromptOptions {
                files: true,
                directories: false,
                multiple: !self.library.classic,
                prompt: None,
            },
            crate::packages::PickKind::ImportTemplates => PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: None,
            },
            crate::packages::PickKind::AddUserPackages => PathPromptOptions {
                files: false,
                directories: true,
                multiple: true,
                prompt: None,
            },
            crate::packages::PickKind::ExportRepositories
            | crate::packages::PickKind::SavePreview(_)
            | crate::packages::PickKind::ExportTemplate { .. } => {
                let suggested = match &kind {
                    crate::packages::PickKind::ExportRepositories
                    | crate::packages::PickKind::SavePreview(_) => {
                        Some("repositories.alcomrepositories".to_string())
                    }
                    crate::packages::PickKind::ExportTemplate { display_name } => {
                        Some(format!("{display_name}.alcomtemplate"))
                    }
                    _ => None,
                };
                let directory = self.env.io.resolve(Path::new(""));
                cx.spawn(async move |_view, cx| {
                    let picked =
                        cx.update(|app| app.prompt_for_new_path(&directory, suggested.as_deref()));
                    // The save dialog answers a single path; the shared
                    // parse takes the open-dialog shape, so the selection
                    // wraps into it. The outcome handling is
                    // `handle_packages_pick`.
                    let outcome = parse_picker_outcome(
                        picked
                            .await
                            .map(|inner| inner.map(|selection| selection.map(|path| vec![path]))),
                        keep_paths,
                    );
                    cx.update(|app| {
                        let Some(view) = weak.upgrade() else {
                            return;
                        };
                        view.update(app, |view, cx| view.handle_packages_pick(kind, outcome, cx));
                    });
                })
                .detach();
                return;
            }
        };
        cx.spawn(async move |_view, cx| {
            let outcome = prompt_and_parse(cx, options, keep_paths).await;
            cx.update(|app| {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                view.update(app, |view, cx| view.handle_packages_pick(kind, outcome, cx));
            });
        })
        .detach();
    }

    /// The packages pickers' outcome handling — the shared seam of the
    /// open- and save-dialog branches. A cancelled pick is a no-op (the
    /// old `NoFilePicked`/`NoFolderSelected`); a picker failure is logged
    /// without a toast — #042's unified policy (old-UI evidence:
    /// picker.rs's module doc).
    fn handle_packages_pick(
        &mut self,
        kind: crate::packages::PickKind,
        outcome: PickerOutcome<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            PickerOutcome::Selected(paths) => {
                if let Some(screen) = self.packages.as_mut() {
                    screen.picked(kind, paths);
                }
                cx.notify();
            }
            // The raw parse never yields an invalid selection.
            PickerOutcome::Cancelled | PickerOutcome::InvalidSelection => {}
            PickerOutcome::Failed(err) => {
                let name = match kind {
                    crate::packages::PickKind::ImportRepositories => "import-repositories",
                    crate::packages::PickKind::ExportRepositories
                    | crate::packages::PickKind::SavePreview(_) => "export-repositories",
                    crate::packages::PickKind::ImportTemplates => "import-templates",
                    crate::packages::PickKind::AddUserPackages => "add-user-packages",
                    crate::packages::PickKind::ExportTemplate { .. } => "export-template",
                };
                log::error!("the {name} picker failed: {err}");
            }
        }
    }

    /// The launch-arguments dialog's customize input at `index`.
    fn set_settings_launch_arg(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        let Some(screen) = self.settings.as_mut() else {
            return;
        };
        if screen.saving_dialog() {
            return;
        }
        let Some(SettingsDialog::LaunchArguments(dialog)) = &mut screen.dialog else {
            return;
        };
        if let Some(slot) = dialog.args.get_mut(index) {
            *slot = value.to_string();
        }
        cx.notify();
    }

    /// The env-vars dialog's name input at `index`.
    fn set_settings_env_name(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        let Some(screen) = self.settings.as_mut() else {
            return;
        };
        if screen.saving_dialog() {
            return;
        }
        let Some(SettingsDialog::EnvironmentVariables(dialog)) = &mut screen.dialog else {
            return;
        };
        if let Some(entry) = dialog.entries.get_mut(index) {
            entry.0 = value.to_string();
        }
        cx.notify();
    }

    /// The env-vars dialog's value input at `index`.
    fn set_settings_env_value(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        let Some(screen) = self.settings.as_mut() else {
            return;
        };
        if screen.saving_dialog() {
            return;
        }
        let Some(SettingsDialog::EnvironmentVariables(dialog)) = &mut screen.dialog else {
            return;
        };
        if let Some(entry) = dialog.entries.get_mut(index) {
            entry.1 = value.to_string();
        }
        cx.notify();
    }

    /// The packages screen's search query.
    fn set_packages_search(&mut self, search: &str, cx: &mut Context<Self>) {
        let Some(screen) = self.packages.as_mut() else {
            return;
        };
        self.library.query_selected = false;
        self.library.templates.scroll.set_offset(Default::default());
        screen.set_search(search.to_string());
        cx.notify();
    }

    /// The add-repository dialog's url field.
    fn set_packages_add_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some(screen) = self.packages.as_mut() else {
            return;
        };
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            url: field, ..
        })) = screen.dialog_mut()
        else {
            return;
        };
        *field = url.to_string();
        screen.sources.origin = None;
        self.library.query_selected = false;
        cx.notify();
    }

    /// The add-repository dialog's header-name input at `index`.
    fn set_packages_add_header_name(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        let Some(screen) = self.packages.as_mut() else {
            return;
        };
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering { rows, .. })) =
            screen.dialog_mut()
        else {
            return;
        };
        if let Some(row) = rows.get_mut(index) {
            row.name = value.to_string();
            self.library.query_selected = false;
        }
        cx.notify();
    }

    /// The add-repository dialog's header-value input at `index`.
    fn set_packages_add_header_value(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        let Some(screen) = self.packages.as_mut() else {
            return;
        };
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering { rows, .. })) =
            screen.dialog_mut()
        else {
            return;
        };
        if let Some(row) = rows.get_mut(index) {
            row.value = value.to_string();
            self.library.query_selected = false;
        }
        cx.notify();
    }

    /// The Alcom card's report-issue button: the old `reportIssue` opens the
    /// issue-new URL (with its labels, template and global-info query
    /// parameters) in the system browser.
    pub(crate) fn report_issue(&mut self) {
        let global = self.settings_global_info();
        let mut version = global.version.clone();
        match &global.commit_hash {
            Some(hash) => version.push_str(&format!(" ({hash})")),
            None => version.push_str(" (unknown commit)"),
        }
        let url = format!(
            "https://github.com/vrc-get/vrc-get/issues/new?labels=bug,vrc-get-gui&template=01_gui_bug-report.yml&os={}&webview-version={}&version={}",
            form_urlencoded(&format!("{} - {}", global.os_info, global.arch)),
            form_urlencoded(&global.webview_version),
            form_urlencoded(&version),
        );
        if let Err(err) = os::open_that(&url) {
            log::error!("failed to open the issue URL: {err}");
        }
    }

    /// Install the package manager fixture for interaction tests.
    #[cfg(test)]
    pub(crate) fn seed_manage_for_capture(
        &mut self,
        project_path: String,
        data: crate::manage::view::ManageData,
        unity_selected: Option<usize>,
    ) {
        let env = self.env.clone();
        let mut manage = ManageScreen::new(project_path, env);
        manage.seed_for_capture(data, unity_selected);
        self.manage = Some(manage);
        // The startup-routed wizard (ticket #018) must not replace the
        // manage shell in the captures.
        self.setup = None;
    }

    /// Open an update dialog at the specified step for tests.
    #[cfg(test)]
    pub(crate) fn seed_update_dialog_for_capture(&mut self, flow: UpdateFlow) {
        // The old mount-time check (providers.tsx:116-120) lands the query
        // data before opening the dialog and the sidebar chip renders from
        // the same state, so the seeded captures carry the chip too.
        if let Some(update) = flow.update() {
            self.available_update = Some(update.latest_version.clone());
        }
        self.update_dialog = Some(flow);
        // The old dialog auto-focuses its first focusable element; the
        // baseline shows the ring around Dismiss.
        self.pending_update_dialog_focus = true;
    }

    /// Re-derives the mismatch dialog's open state after a data install —
    /// the old UI's auto-open effect: the dialog opens while undecided and
    /// the load found projects that exist on only one side; once decided
    /// the state is kept. A freshly opened dialog initializes its keep set
    /// from the ALCOM-only projects (the old `useState` mount initializer).
    fn sync_mismatch_state(&mut self) {
        let (only_in_vcc, only_in_vrc_get) = match &self.state {
            ProjectListState::Loaded(projects) => (
                projects.only_in_vcc().len(),
                projects.only_in_vrc_get().len(),
            ),
            _ => (0, 0),
        };
        let previous = self.mismatch_open;
        self.mismatch_open =
            listing::mismatch_dialog_next(only_in_vcc, only_in_vrc_get, self.mismatch_open);
        if self.mismatch_open == Some(true)
            && previous != Some(true)
            && let ProjectListState::Loaded(projects) = &self.state
        {
            self.keep_projects = projects
                .only_in_vrc_get()
                .iter()
                .map(|project| project.path().to_string())
                .collect();
        }
    }

    fn queue_project_list_job<T: Send + 'static>(
        &mut self,
        job: impl Future<Output = T> + Send + 'static,
    ) -> tokio::task::JoinHandle<T> {
        let (done, wait) = tokio::sync::oneshot::channel();
        let previous = self.project_list_job.replace(wait);
        self.env.tokio.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            let result = job.await;
            let _ = done.send(());
            result
        })
    }

    /// Starts a refresh: reads the project list through the core operations
    /// on the tokio runtime and installs the result into the view.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.start_listener_drain(cx);
        self.library.invalidate_details();
        // The old UI keeps the loaded list visible while a refetch runs —
        // `isFetching` dims the rows instead of replacing the list; the
        // loading card only shows before the first successful load.
        if !matches!(self.state, ProjectListState::Loaded(_)) {
            self.state = ProjectListState::Loading;
        }
        self.refreshing = true;
        cx.notify();

        let env = self.env.clone();
        let listener = self.listener.clone();
        let task = self.queue_project_list_job(async move {
            get_projects(&env.settings, &env.io, listener).await
        });
        cx.spawn(async move |view, cx| {
            let state = match task.await {
                Ok(Ok(projects)) => {
                    let count = projects.projects().len();
                    log::info!("project list loaded: {count} projects");
                    ProjectListState::Loaded(projects)
                }
                Ok(Err(err)) => {
                    log::error!("project list refresh failed: {err:?}");
                    ProjectListState::Failed(format!("{err:?}"))
                }
                Err(_) => {
                    log::error!("project list refresh failed: the worker stopped");
                    ProjectListState::Failed("the project list worker stopped".to_string())
                }
            };
            if let Some(view) = view.upgrade() {
                cx.update(|app| {
                    view.update(app, |view, cx| {
                        view.refreshing = false;
                        let loaded = matches!(state, ProjectListState::Loaded(_));
                        view.state = state;
                        view.sync_mismatch_state();
                        if loaded {
                            view.start_unity_status_poll(cx);
                        }
                        cx.notify();
                    });
                });
            }
        })
        .detach();
    }

    /// Starts the background-sync listener drain (ticket #013): the core
    /// calls the listener from a tokio thread; the events ride a channel
    /// and land on the view state on the main thread.
    fn start_listener_drain(&mut self, cx: &mut Context<Self>) {
        if self.listener_started {
            return;
        }
        self.listener_started = true;
        let Some(mut rx) = self.listener_rx.take() else {
            return;
        };
        cx.spawn(async move |view, cx| {
            while let Some(event) = rx.recv().await {
                let Some(strong) = view.upgrade() else {
                    return;
                };
                cx.update(|app| strong.update(app, |view, cx| view.apply_list_event(event, cx)));
            }
        })
        .detach();
    }

    /// Applies one background-sync event — the old `projects-update-in-progress`
    /// and `projects-updated` listeners (ticket #013).
    fn apply_list_event(&mut self, event: ListEvent, cx: &mut Context<Self>) {
        match event {
            ListEvent::InProgress(in_progress) => {
                self.in_progress = in_progress;
                cx.notify();
            }
            ListEvent::Updated(info) => {
                let ProjectListState::Loaded(projects) = &mut self.state else {
                    return;
                };
                if projects.update_real_project_info(&info) {
                    cx.notify();
                }
            }
        }
    }

    /// Whether the rows render in their loading state — the old rows
    /// receive `result.isFetching` alone; the background-sync flag feeds
    /// only the header's refresh feedback.
    fn loading(&self) -> bool {
        self.refreshing
    }

    /// Starts the Unity status poll once the list is loaded — the old
    /// per-row `projectUnityStatus` react-query. One timer drives every
    /// visible project: 1s while any project is Opening/Open, 5s otherwise
    /// (the old `refetchInterval`).
    fn start_unity_status_poll(&mut self, cx: &mut Context<Self>) {
        if self.unity_poll_active {
            return;
        }
        self.unity_poll_active = true;
        cx.spawn(async move |view, cx| {
            loop {
                let interval = match view.upgrade() {
                    Some(strong) => {
                        cx.update(|app| strong.update(app, |view, cx| view.poll_unity_statuses(cx)))
                    }
                    None => return,
                };
                cx.background_executor().timer(interval).await;
            }
        })
        .detach();
    }

    /// Rebuilds the Unity status map for the visible projects and returns
    /// the next poll interval.
    fn poll_unity_statuses(&mut self, cx: &mut Context<Self>) -> Duration {
        let paths: Vec<String> = self
            .visible_projects()
            .iter()
            .map(|project| project.path().to_string())
            .collect();
        let mut next: HashMap<String, UnityStatusInfo> = HashMap::new();
        let mut interval = Duration::from_secs(5);
        for path in &paths {
            let info = unity::unity_status_info(&self.env.unity_state, Path::new(path));
            if matches!(
                info.kind,
                unity::UnityStatusKind::Opening | unity::UnityStatusKind::Open
            ) {
                interval = Duration::from_secs(1);
            }
            next.insert(path.clone(), info);
        }
        if next != self.unity_statuses {
            self.unity_statuses = next;
            cx.notify();
        }
        interval
    }

    /// Focuses the search field — the old Find key (F3 / Cmd-F / Ctrl-F,
    /// bound in `app::run`) focuses `searchRef`.
    pub(crate) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.template_modal_open() {
            return;
        }
        if self.settings.is_some() && !self.library.classic {
            self.focus_settings_search(window, cx);
            return;
        }
        // The log screen's search field takes the Find key while it is
        // open (the old `/log` route mounts its own `searchRef`).
        if let Some(logs) = self.logs.as_mut() {
            let handle = logs
                .search_fh
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            handle.focus(window, cx);
            return;
        }
        // The manage screen's search field takes the Find key while it
        // is open (the old route mounts its own `searchRef`).
        if let Some(manage) = self.manage.as_mut() {
            if manage.workspace.review_focus.is_some() {
                return;
            }
            let handle = manage
                .search_fh
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            handle.focus(window, cx);
            return;
        }
        // The packages screen's search field takes the Find key while it
        // is open (the old route mounts its own `searchRef`).
        if let Some(screen) = self.packages.as_mut() {
            if screen.dialog().is_some() || screen.sources.export || screen.local_dialog_open() {
                return;
            }
            let handle = screen
                .search_fh
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            handle.focus(window, cx);
            return;
        }
        let handle = self
            .search_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        handle.focus(window, cx);
    }

    /// Whether the Open Unity double-click guard is active for
    /// `project_path` — the old `PreventDoubleClick`'s 1000ms window,
    /// scoped per row.
    fn open_unity_guard_active(&self, project_path: &str) -> bool {
        self.open_unity_guard
            .get(project_path)
            .is_some_and(|until| Instant::now() < *until)
    }

    /// Arms the Open Unity guard for `project_path`: that row's buttons
    /// render disabled for a second, then a timer re-enables them.
    fn arm_open_unity_guard(&mut self, project_path: String, cx: &mut Context<Self>) {
        self.open_unity_guard.insert(
            project_path.clone(),
            Instant::now() + Duration::from_secs(1),
        );
        cx.notify();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1000))
                .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    view.open_unity_guard.remove(&project_path);
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// Queues a toast — the old react-toastify queue with its 5000ms
    /// auto-close; the countdown task drives the bar's `remaining`
    /// fraction and removes the toast at the deadline (the kit stack
    /// renders whatever state it is given).
    pub(crate) fn push_toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.push_rich_toast(kind, title.into(), None, cx);
    }

    /// Pushes a toast whose title carries inline styling runs — the old
    /// `tc()` keeps the `<b>` / `<br>` markup (i18n.ts).
    pub(crate) fn push_rich_toast(
        &mut self,
        kind: ToastKind,
        title: SharedString,
        runs: Option<Vec<TextRun>>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let mut data = ToastData::new(id, kind, title);
        if let Some(runs) = runs {
            data = data.with_title_runs(runs);
        }
        self.toasts.push(data);
        cx.notify();
        cx.spawn(async move |view, cx| {
            // 30 × 100ms — the old `ToastContainer`'s `autoClose={3000}`
            // (providers.tsx).
            for step in 1..=30usize {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let alive = cx.update(|app| {
                    let Some(strong) = view.upgrade() else {
                        return false;
                    };
                    strong.update(app, |view, cx| {
                        let Some(index) = view.toasts.iter().position(|toast| toast.id == id)
                        else {
                            return false;
                        };
                        if step == 30 {
                            view.toasts.remove(index);
                        } else {
                            view.toasts[index].remaining = 1.0 - step as f32 / 30.0;
                        }
                        cx.notify();
                        true
                    })
                });
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// Surfaces a thrown core error — the old `toastThrownError`:
    /// unrecoverable errors are skipped silently, localizable ones render
    /// their translation, anything else its raw message.
    pub(crate) fn push_thrown_error(&mut self, err: RustError, cx: &mut Context<Self>) {
        match ThrownError::of(err) {
            ThrownError::Skipped => {}
            ThrownError::Localizable { id, values } => {
                let (title, runs) = self.tr_rich(&id, &values);
                self.push_rich_toast(ToastKind::Error, title, Some(runs), cx);
            }
            ThrownError::Raw(message) => {
                self.push_toast(ToastKind::Error, message, cx);
            }
        }
    }

    /// Translates `key` with `values` into a toast title's parts — the old
    /// `tc()` renders the markup (`<b>`, `<br>`, …) with the same inline
    /// styling the dialog paragraphs use (i18n.ts).
    fn tr_rich(&self, key: &str, values: &Values) -> (SharedString, Vec<TextRun>) {
        dialogs::rich_parts(
            self.theme_state.theme(),
            &self.env.locales,
            self.language,
            key,
            values,
        )
    }

    /// The keystroke target — the focused text field the input handler
    /// routes keys to (ticket #058): detected by focus handles, in the
    /// fixed precedence order manage search → packages search and
    /// add-repository fields → log search → settings dialog fields →
    /// launch-options arguments → the interaction dialog's name field →
    /// the header's search query.
    fn input_target(&self, window: &Window) -> InputTarget {
        if self.template_input_focused(window) {
            return InputTarget::TemplateField;
        }
        if let Some(manage) = &self.manage
            && let Some(handle) = &manage.search_fh
            && handle.is_focused(window)
        {
            return InputTarget::ManageSearch;
        }
        if let Some(screen) = &self.packages {
            if let Some(handle) = &screen.search_fh
                && handle.is_focused(window)
            {
                return InputTarget::PackagesSearch;
            }
            if screen
                .sources
                .import_focus
                .as_ref()
                .is_some_and(|f| f.is_focused(window))
            {
                return InputTarget::PackagesImportText;
            }
            if let Some(handle) = &screen.url_fh
                && handle.is_focused(window)
            {
                return InputTarget::PackagesAddUrl;
            }
            for (index, handle) in screen.header_fhs.iter().enumerate() {
                if handle.is_focused(window) {
                    let (row, is_value) = crate::packages::header_fh_decode(index);
                    return if is_value {
                        InputTarget::PackagesAddHeaderValue(row)
                    } else {
                        InputTarget::PackagesAddHeaderName(row)
                    };
                }
            }
        }
        // The log screen's search field (the old `/log` route's
        // `searchRef`).
        if let Some(logs) = &self.logs
            && let Some(handle) = &logs.search_fh
            && handle.is_focused(window)
        {
            return InputTarget::LogSearch;
        }
        if self.settings.is_some()
            && self
                .library
                .preferences
                .search
                .as_ref()
                .is_some_and(|f| f.is_focused(window))
        {
            return InputTarget::SettingsSearch;
        }
        if let Some(screen) = &self.settings
            && let Some(dialog) = &screen.dialog
        {
            for (index, handle) in screen.dialog_field_fhs.iter().enumerate() {
                if handle.is_focused(window) {
                    return match dialog {
                        SettingsDialog::LaunchArguments(_) => InputTarget::SettingsLaunchArg(index),
                        SettingsDialog::EnvironmentVariables(_) => {
                            if index % 2 == 0 {
                                InputTarget::SettingsEnvName(index / 2)
                            } else {
                                InputTarget::SettingsEnvValue(index / 2)
                            }
                        }
                    };
                }
            }
        }
        if let Some(ProjectDialog::LaunchOptions(_)) = &self.dialog {
            for (index, handle) in self.launch_options_fhs.iter().enumerate() {
                if handle.is_focused(window) {
                    return InputTarget::LaunchOptionArg(index);
                }
            }
        }
        if let Some(handle) = &self.dialog_field_fh
            && handle.is_focused(window)
        {
            return match &self.dialog {
                Some(ProjectDialog::Rename(_)) => InputTarget::RenameName,
                Some(ProjectDialog::Copy(_)) => InputTarget::CopyName,
                Some(ProjectDialog::Create(_)) => InputTarget::CreateName,
                _ => InputTarget::Search,
            };
        }
        InputTarget::Search
    }

    /// The focused field's text — the input handler's backing string:
    /// the keystroke target's read side ([`focused_text`]), in the
    /// detection's fixed precedence (ticket #058).
    fn focused_field_text(&self, window: &Window) -> String {
        match self.input_target(window) {
            InputTarget::Search => self.search_query.clone(),
            InputTarget::ManageSearch => {
                focused_text(self.manage.as_ref(), |manage| Some(manage.search.clone()))
            }
            InputTarget::SettingsSearch => self.library.preferences.query.clone(),
            InputTarget::LogSearch => {
                focused_text(self.logs.as_ref(), |logs| Some(logs.search().to_string()))
            }
            InputTarget::RenameName => focused_text(self.dialog.as_ref(), |dialog| match dialog {
                ProjectDialog::Rename(state) => Some(state.name.clone()),
                _ => None,
            }),
            InputTarget::CopyName => focused_text(self.dialog.as_ref(), |dialog| match dialog {
                ProjectDialog::Copy(state) => Some(state.name_raw.clone()),
                _ => None,
            }),
            InputTarget::TemplateField => self.template_input_text(),
            InputTarget::CreateName => focused_text(self.dialog.as_ref(), |dialog| match dialog {
                ProjectDialog::Create(state) => Some(state.name_raw.clone()),
                _ => None,
            }),
            InputTarget::LaunchOptionArg(index) => {
                focused_text(self.dialog.as_ref(), |dialog| match dialog {
                    ProjectDialog::LaunchOptions(state) => {
                        state.dialog.displayed().get(index).cloned()
                    }
                    _ => None,
                })
            }
            InputTarget::SettingsLaunchArg(index) => {
                focused_text(self.settings.as_ref(), |screen| match &screen.dialog {
                    Some(SettingsDialog::LaunchArguments(dialog)) => {
                        dialog.displayed().get(index).cloned()
                    }
                    _ => None,
                })
            }
            InputTarget::SettingsEnvName(index) => {
                focused_text(self.settings.as_ref(), |screen| match &screen.dialog {
                    Some(SettingsDialog::EnvironmentVariables(dialog)) => {
                        dialog.entries.get(index).map(|entry| entry.0.clone())
                    }
                    _ => None,
                })
            }
            InputTarget::SettingsEnvValue(index) => {
                focused_text(self.settings.as_ref(), |screen| match &screen.dialog {
                    Some(SettingsDialog::EnvironmentVariables(dialog)) => {
                        dialog.entries.get(index).map(|entry| entry.1.clone())
                    }
                    _ => None,
                })
            }
            InputTarget::PackagesImportText => self.packages.as_ref().unwrap().sources.list.clone(),
            InputTarget::PackagesSearch => focused_text(self.packages.as_ref(), |screen| {
                Some(screen.search().to_string())
            }),
            InputTarget::PackagesAddUrl => {
                focused_text(self.packages.as_ref(), |screen| match screen.dialog() {
                    Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                        url,
                        ..
                    })) => Some(url.clone()),
                    _ => None,
                })
            }
            InputTarget::PackagesAddHeaderName(index) => {
                focused_text(self.packages.as_ref(), |screen| match screen.dialog() {
                    Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                        rows,
                        ..
                    })) => rows.get(index).map(|row| row.name.clone()),
                    _ => None,
                })
            }
            InputTarget::PackagesAddHeaderValue(index) => {
                focused_text(self.packages.as_ref(), |screen| match screen.dialog() {
                    Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                        rows,
                        ..
                    })) => rows.get(index).map(|row| row.value.clone()),
                    _ => None,
                })
            }
        }
    }

    /// The rename dialog's input handler.
    fn set_rename_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Rename(state)) = &mut self.dialog else {
            return;
        };
        self.library.query_selected = false;
        state.name = name.to_string();
        cx.notify();
    }

    /// The copy dialog's name input handler: the debounced check
    /// reschedules.
    fn set_copy_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Copy(state)) = &mut self.dialog else {
            return;
        };
        self.library.query_selected = false;
        state.name_raw = name.to_string();
        self.schedule_copy_check(cx);
    }

    /// Reschedules the copy dialog's name check — the old 500ms debounce
    /// (a stale generation never lands).
    fn schedule_copy_check(&mut self, cx: &mut Context<Self>) {
        self.copy_check_generation += 1;
        let generation = self.copy_check_generation;
        let Some(ProjectDialog::Copy(state)) = &mut self.dialog else {
            return;
        };
        state.check = dialogs::CopyNameCheck::Checking;
        let location = state.location.to_string_lossy().into_owned();
        let name = state.name_raw.trim().to_string();
        cx.notify();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    if view.copy_check_generation != generation {
                        return;
                    }
                    let Some(ProjectDialog::Copy(state)) = &mut view.dialog else {
                        return;
                    };
                    state.check =
                        dialogs::CopyNameCheck::Done(check_project_name(&location, &name));
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// The copy dialog's "Select" button — the old `utilPickDirectory`:
    /// the native directory picker replaces the location and re-runs the
    /// name check. A cancelled pick is a no-op (the old
    /// `NoFolderSelected`); a picker failure is logged without a toast
    /// (ticket #042 — the old UI never toasted a picker failure).
    pub(crate) fn pick_copy_location(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let outcome = prompt_and_parse(
                cx,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: None,
                },
                keep_paths,
            )
            .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| strong.update(app, |view, cx| view.handle_copy_pick(outcome, cx)));
        })
        .detach();
    }

    /// The copy picker's outcome handling. A cancelled pick is a no-op
    /// (the old `NoFolderSelected`); a picker failure is logged without
    /// a toast — #042's unified policy (old-UI evidence: picker.rs's
    /// module doc).
    fn handle_copy_pick(&mut self, outcome: PickerOutcome<PathBuf>, cx: &mut Context<Self>) {
        match outcome {
            PickerOutcome::Selected(paths) => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                if let Some(ProjectDialog::Copy(state)) = &mut self.dialog {
                    state.location = path;
                }
                self.schedule_copy_check(cx);
                cx.notify();
            }
            // The copy flow parses raw — a selection is never invalid.
            PickerOutcome::Cancelled | PickerOutcome::InvalidSelection => {}
            PickerOutcome::Failed(err) => {
                log::error!("the copy-location picker failed: {err}");
            }
        }
    }

    /// The chevron menu's open state (the old `DropdownMenu`). The
    /// screen's single-open coordinator (the old radix menus dismiss each
    /// other): opening it closes the grid-sort and row menus.
    fn set_create_menu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.create_menu_open = open;
        if open {
            self.grid_sort_menu_open = false;
            self.open_menu = None;
        }
        cx.notify();
    }

    /// The grid-sorting select's menu open state — the coordinator's
    /// sibling: opening it closes the chevron and row menus (called from
    /// the grid view's select wiring).
    pub(crate) fn set_grid_sort_menu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.grid_sort_menu_open = open;
        if open {
            self.create_menu_open = false;
            self.open_menu = None;
        }
        cx.notify();
    }

    /// Starts the create-project flow — the old `startCreateProject` →
    /// `createProject` (`-create-project.tsx:41`): fetches the creation
    /// information, then opens the `EnteringInformation` dialog. A fetch
    /// failure toasts the thrown error and opens nothing (the old
    /// mutation's `onError`).
    fn start_create_project(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            // The flow owns its template store: `create_project` re-reads
            // it through the information's `templates_version`, so the
            // fetch and the creation must share one store (the old GUI's
            // managed `TemplatesState`).
            let templates_state = Arc::new(TemplatesState::default());
            let result = get_project_creation_information(
                &env.settings,
                &templates_state,
                &env.config,
                &env.io,
            )
            .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match result {
                    Ok(info) => {
                        if !view.library.classic {
                            if view.native_library_open() && view.dialog.is_none() {
                                view.start_template_project(info, templates_state, None, cx);
                            }
                            return;
                        }
                        view.dialog = Some(ProjectDialog::Create(create::initial_state(
                            info,
                            templates_state,
                            cx,
                        )));
                        view.dialog_field_fh = Some(cx.focus_handle());
                        view.schedule_create_check(cx);
                        cx.notify();
                    }
                    Err(err) => view.push_thrown_error(err, cx),
                })
            });
        })
        .detach();
    }

    /// The create dialog's name input handler: reschedules the debounced
    /// check.
    fn set_create_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Create(state)) = &mut self.dialog else {
            return;
        };
        state.name_raw = name.to_string();
        self.schedule_create_check(cx);
    }

    /// Reschedules the create dialog's name check — the old 500ms debounce
    /// (a stale generation never lands).
    pub(crate) fn schedule_create_check(&mut self, cx: &mut Context<Self>) {
        self.create_check_generation += 1;
        let generation = self.create_check_generation;
        let Some(ProjectDialog::Create(state)) = &mut self.dialog else {
            return;
        };
        state.check = dialogs::CopyNameCheck::Checking;
        let location = state.location.to_string_lossy().into_owned();
        let name = state.name_raw.trim().to_string();
        cx.notify();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    if view.create_check_generation != generation {
                        return;
                    }
                    let Some(ProjectDialog::Create(state)) = &mut view.dialog else {
                        return;
                    };
                    state.check =
                        dialogs::CopyNameCheck::Done(check_project_name(&location, &name));
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// The create dialog's "Select" button — the old
    /// `environmentPickProjectDefaultPath` (settings.rs:211): the native
    /// directory picker applies the picked path to the settings, moves the
    /// dialog's location and the last-picked marker, and re-runs the name
    /// check. A cancelled pick is a no-op apart from the old command's
    /// save-on-cancel (the intentional asymmetry noted there); a non-UTF-8
    /// pick toasts the invalid-directory error; an apply failure toasts
    /// the thrown error (the old mutation's `onError`); a picker failure
    /// is logged without a toast (ticket #042 — the old UI never toasted
    /// a picker failure). The old command seeds the picker from the
    /// current default path — the gpui picker has no seed.
    pub(crate) fn create_pick_location(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            // The old command's three picker outcomes; a picker failure
            // (logged without a toast — ticket #042) and an empty
            // single-selection both return before the settings chain (the
            // old take-first early return skips the save-on-cancel).
            let outcome = prompt_and_parse(
                cx,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: None,
                },
                validated_dirs,
            )
            .await;
            let Some(pick) = Self::create_pick_stage(outcome) else {
                return;
            };

            // The old command's settings chain: `load_mut`, then
            // `maybe_save` in every branch (the save-on-cancel asymmetry
            // is intentional); a failure throws to the mutation's
            // `onError`.
            enum Outcome {
                Cancelled,
                Invalid,
                Applied(String),
            }
            let outcome = async {
                let settings_ref = env.settings.load_mut(&env.io).await?;
                settings_ref.maybe_save().await?;
                match pick {
                    CreatePick::Cancelled => Ok(Outcome::Cancelled),
                    CreatePick::Invalid => Ok(Outcome::Invalid),
                    CreatePick::Selected(dir) => {
                        // The old comment: the save releases the mut ref
                        // so the core operation can take a fresh one.
                        alcom_core::operations::settings::apply_picked_project_default_path(
                            &env.settings,
                            &env.io,
                            &dir,
                        )
                        .await?;
                        Ok(Outcome::Applied(dir))
                    }
                }
            }
            .await;
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(err) => {
                    let Some(strong) = view.upgrade() else {
                        return;
                    };
                    cx.update(|app| strong.update(app, |view, cx| view.push_thrown_error(err, cx)));
                    return;
                }
            };
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match outcome {
                    Outcome::Cancelled => {}
                    Outcome::Invalid => {
                        view.push_toast(
                            ToastKind::Error,
                            view.tr("general:toast:invalid directory"),
                            cx,
                        );
                    }
                    Outcome::Applied(dir) => {
                        if let Some(ProjectDialog::Create(state)) = &mut view.dialog {
                            state.location = PathBuf::from(&dir);
                            state.last_picked_location = PathBuf::from(&dir);
                        }
                        // The location change re-runs the name check (the
                        // old query keys on the location).
                        view.schedule_create_check(cx);
                        cx.notify();
                    }
                })
            });
        })
        .detach();
    }

    /// Maps the picker outcome onto the old command's pick result. A
    /// picker failure is logged and yields `None` — the flow returns
    /// before the settings chain (#042's unified policy: old-UI evidence
    /// in picker.rs's module doc). The empty single-selection also
    /// yields `None` (the old take-first early return).
    fn create_pick_stage(outcome: PickerOutcome<String>) -> Option<CreatePick> {
        match outcome {
            PickerOutcome::Failed(err) => {
                log::error!("the create-location picker failed: {err}");
                None
            }
            PickerOutcome::Cancelled => Some(CreatePick::Cancelled),
            PickerOutcome::InvalidSelection => Some(CreatePick::Invalid),
            PickerOutcome::Selected(dirs) => dirs.into_iter().next().map(CreatePick::Selected),
        }
    }

    /// The create dialog's "Create" button — the old
    /// `environmentCreateProject` call inside `createProject`
    /// (`-create-project.tsx:60`): the dialog swaps to the creating
    /// spinner, then the core creates the project. Success closes the
    /// dialog, toasts, refreshes the list, and opens the new project's
    /// manage screen; missing Unity packages swap in the sub-dialog (its
    /// Close returns without toast, navigation, or invalidation — the old
    /// `askClosing`); a failure toasts the thrown error and closes (the
    /// old `using` disposal).
    pub(crate) fn create_create(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Create(state)) = &self.dialog else {
            return;
        };
        if !create::create_enabled(&state.check) {
            return;
        }
        let location = state.location.to_string_lossy().into_owned();
        let name = state.name_raw.trim().to_string();
        let template_id = state.template_id.clone();
        let unity_version = state.unity_version.clone();
        let template_version = state.info.templates_version();
        let templates_state = Arc::clone(&state.templates_state);
        // The old flow: the form dialog is replaced by the creating
        // spinner while the command runs.
        if let Some(ProjectDialog::Create(state)) = &mut self.dialog {
            state.phase = CreatePhase::Creating;
        }
        let env = self.env.clone();
        cx.notify();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let result = create_project(
                &env.packages,
                &env.settings,
                &env.config,
                &templates_state,
                &env.io,
                &env.http,
                &location,
                &name,
                &template_id,
                template_version,
                &unity_version,
            )
            .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match result {
                    Ok(TauriCreateProjectResult::Successful) => {
                        view.dialog = None;
                        view.push_toast(
                            ToastKind::Success,
                            view.tr("projects:toast:project created"),
                            cx,
                        );
                        // The old mutation invalidates the project-list
                        // query; the navigation remounts the manage screen.
                        view.refresh(cx);
                        let project_path = format!("{location}{}{name}", std::path::MAIN_SEPARATOR);
                        view.open_manage(project_path, cx);
                    }
                    Ok(TauriCreateProjectResult::MissingUnityPackages { paths }) => {
                        // The old `askClosing`: the spinner is replaced by
                        // the missing-packages dialog; its Close returns
                        // without toast, navigation, or invalidation.
                        if let Some(ProjectDialog::Create(state)) = &mut view.dialog {
                            state.phase = CreatePhase::MissingUnityPackages { paths };
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        // The old `catch` toasts the thrown error; the
                        // `using` disposal then closes the spinner.
                        view.dialog = None;
                        view.push_thrown_error(err, cx);
                    }
                })
            });
        })
        .detach();
    }

    /// The chevron menu's "Add Existing Project" — the old
    /// `addProjectWithPicker` (`index.tsx:182`): picks folders (multiple),
    /// adds them to the project list through the core, and toasts per
    /// outcome — a cancelled pick is a no-op and a picker failure is
    /// logged without a toast (ticket #042; the old UI never toasted a
    /// picker failure). The list refresh runs after every outcome (the
    /// old `onSettled`).
    pub(crate) fn add_existing_project(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            // The old command maps a cancelled pick to `NoFolderSelected`
            // (a no-op) and a non-UTF-8 pick to `InvalidSelection`; a
            // picker failure is logged at the pick stage (ticket #042).
            let outcome = prompt_and_parse(
                cx,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    // The old `blocking_pick_folders` picks multiple.
                    multiple: true,
                    prompt: None,
                },
                validated_dirs,
            )
            .await;
            let picked = Self::add_pick_stage(outcome);
            // The core add runs only for the picked paths.
            let core_outcome = match &picked {
                AddPick::Paths(dirs) => {
                    Some(add_projects_from_paths(&env.settings, &env.io, dirs.clone()).await)
                }
                _ => None,
            };
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    view.settle_add_pick(picked, core_outcome, cx)
                });
            });
        })
        .detach();
    }

    /// Maps the add flow's picker outcome onto the old command's result;
    /// a picker failure is logged here and toasts nothing downstream
    /// (#042's unified policy: old-UI evidence in picker.rs's module
    /// doc).
    fn add_pick_stage(outcome: PickerOutcome<String>) -> AddPick {
        match outcome {
            PickerOutcome::Cancelled => AddPick::Cancelled,
            PickerOutcome::InvalidSelection => AddPick::Invalid,
            PickerOutcome::Selected(dirs) => AddPick::Paths(dirs),
            PickerOutcome::Failed(err) => {
                log::error!("the add-project picker failed: {err}");
                AddPick::Failed
            }
        }
    }

    /// Settles the add flow's pick — the old mutation's outcome switch —
    /// then runs the old `onSettled`'s list refresh. A picker failure
    /// toasts nothing (it is logged at the pick stage; ticket #042).
    fn settle_add_pick(
        &mut self,
        picked: AddPick,
        core_outcome: Option<Result<AddProjectsOutcome, RustError>>,
        cx: &mut Context<Self>,
    ) {
        match picked {
            AddPick::Cancelled => {}
            AddPick::Invalid => {
                self.push_toast(
                    ToastKind::Error,
                    self.tr("general:toast:invalid directory"),
                    cx,
                );
            }
            // Ticket #042: the picker failure is logged at the pick
            // stage and toasts nothing.
            AddPick::Failed => {}
            AddPick::Paths(_) => match core_outcome {
                Some(Ok(AddProjectsOutcome::Successful)) => {
                    self.push_toast(
                        ToastKind::Success,
                        self.tr("projects:toast:project added"),
                        cx,
                    );
                }
                Some(Ok(AddProjectsOutcome::AlreadyAdded)) => {
                    self.push_toast(
                        ToastKind::Error,
                        self.tr("projects:toast:project already exists"),
                        cx,
                    );
                }
                Some(Ok(AddProjectsOutcome::InvalidSelection)) => {
                    self.push_toast(
                        ToastKind::Error,
                        self.tr("general:toast:invalid directory"),
                        cx,
                    );
                }
                Some(Err(err)) => self.push_thrown_error(err, cx),
                None => {}
            },
        }
        // The old `onSettled` invalidates the project-list query.
        self.refresh(cx);
    }

    /// Opens the remove dialog — the old "remove project" entry.
    /// `from_manage` marks the manage-menu entry: the old manage dialog
    /// hardcodes `is_exists: true` (opened with `{path, is_exists: true}`)
    /// while the row-menu entry derives the flag from the loaded list.
    pub(crate) fn open_remove_dialog(
        &mut self,
        project_path: String,
        from_manage: bool,
        cx: &mut Context<Self>,
    ) {
        let is_exists = if from_manage {
            true
        } else {
            match &self.state {
                ProjectListState::Loaded(projects) => projects
                    .projects()
                    .iter()
                    .any(|project| project.path() == project_path && project.is_exists()),
                _ => false,
            }
        };
        self.dialog = Some(ProjectDialog::Remove(dialogs::RemoveDialogState {
            project_path,
            is_exists,
            trash: false,
            pending: false,
            directory_removal_error: None,
        }));
        cx.notify();
    }

    /// Opens the set-display-name dialog — the old menu's "set project
    /// display name" item; the input autofocuses on the first frame (the
    /// old `autoFocus`).
    pub(crate) fn open_rename_dialog(&mut self, project_path: String, cx: &mut Context<Self>) {
        let initial = match &self.state {
            ProjectListState::Loaded(projects) => projects
                .projects()
                .iter()
                .find(|project| project.path() == project_path)
                .map(|project| project.display_name().unwrap_or(project.name()).to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.library.query_selected = false;
        self.dialog = Some(ProjectDialog::Rename(dialogs::RenameDialogState {
            name: initial.clone(),
            initial,
            project_path,
            pending: false,
        }));
        self.dialog_field_fh = Some(cx.focus_handle());
        self.pending_field_focus = true;
        cx.notify();
    }

    /// Opens the copy dialog — the old menu's "copy project" item; the
    /// name check starts immediately (the old query fires on mount).
    ///
    /// `navigate_on_success` marks the manage-menu entry (the old
    /// `copyProject(existingPath, navigate?)`): on success the view
    /// navigates to the copy's manage screen.
    pub(crate) fn open_copy_dialog(
        &mut self,
        project_path: String,
        navigate_on_success: bool,
        cx: &mut Context<Self>,
    ) {
        let old_name = dialogs::name_from_path(&project_path);
        let location = dialogs::directory_from_path(&project_path);
        self.dialog = Some(ProjectDialog::Copy(dialogs::CopyDialogState {
            project_path,
            name_raw: format!("{old_name}-Copy"),
            location,
            check: dialogs::CopyNameCheck::Checking,
            copying: None,
            navigate_on_success,
        }));
        self.dialog_field_fh = Some(cx.focus_handle());
        self.schedule_copy_check(cx);
        cx.notify();
    }

    /// Opens the change-launch-options dialog — the old manage menu's
    /// "change launch options" item (`ProjectButton.onChangeLaunchOptions`):
    /// fetch the project's custom arguments and the environment's default
    /// arguments, then open the dialog with the fetched values. The old
    /// flow leaves a fetch rejection unhandled (no dialog, console error);
    /// this logs it instead.
    pub(crate) fn open_launch_options_dialog(
        &mut self,
        project_path: String,
        cx: &mut Context<Self>,
    ) {
        let env = self.env.clone();
        let path = project_path.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let custom = get_custom_unity_args(&env.io, path.clone()).await;
            let defaults = get_default_unity_arguments(&env.config);
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match (custom, defaults) {
                    (Ok(custom), Ok(defaults)) => {
                        view.dialog = Some(ProjectDialog::LaunchOptions(
                            dialogs::LaunchOptionsDialogState::new(path, custom, defaults),
                        ));
                        view.launch_options_fhs.clear();
                        view.library.argument_scroll.set_offset(Default::default());
                        cx.notify();
                    }
                    (Err(err), _) => {
                        log::error!("failed to read the project's launch arguments: {err:?}");
                    }
                    (_, Err(err)) => {
                        log::error!("failed to read the default launch arguments: {err:?}");
                    }
                })
            });
        })
        .detach();
    }

    /// The launch-options dialog's Save — the old `saveAndClose`: close
    /// with `currentValue` (the list while customizing, `null` for the
    /// defaults), then persist through the core. The old flow never
    /// handles the core call's rejection (no toast); this logs it.
    pub(crate) fn launch_options_save(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::LaunchOptions(state)) = &self.dialog else {
            return;
        };
        let project_path = state.project_path.clone();
        let value = state.dialog.current_value();
        let env = self.env.clone();
        self.dialog = None;
        self.launch_options_fhs.clear();
        cx.notify();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            if let Err(err) = set_custom_unity_args(&env.io, project_path, value).await {
                log::error!("failed to save the project's launch arguments: {err:?}");
            } else {
                let _ = view.update(cx, |view, cx| {
                    view.library.invalidate_details();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The launch-options dialog's Cancel — the old `dialog.close(false)`:
    /// close without persisting.
    pub(crate) fn launch_options_cancel(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.launch_options_fhs.clear();
        cx.notify();
    }

    /// The launch-options dialog's argument input `index` — the old
    /// `reorderableListContext.update(id, value)`.
    fn set_launch_option_arg(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        let Some(ProjectDialog::LaunchOptions(state)) = &mut self.dialog else {
            return;
        };
        if let Some(slot) = state.dialog.args.get_mut(index) {
            self.library.query_selected = false;
            *slot = value.to_string();
        }
        cx.notify();
    }

    /// "Remove from list" / "Remove directory" — the old mutation: on
    /// success the dialog closes, toasts, and refetches; a
    /// directory-removal failure keeps the dialog open with the error
    /// message; a thrown error closes it with a toast.
    pub(crate) fn remove_from_list(&mut self, remove_directory: bool, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Remove(state)) = &mut self.dialog else {
            return;
        };
        state.pending = true;
        state.directory_removal_error = None;
        let project_path = state.project_path.clone();
        let env = self.env.clone();
        cx.notify();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let result =
                remove_project(&env.settings, &env.io, &project_path, remove_directory).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match result {
                    Ok(TauriRemoveProjectResult::Successful) => {
                        view.dialog = None;
                        view.push_toast(
                            ToastKind::Success,
                            view.tr("projects:toast:project removed"),
                            cx,
                        );
                        view.refresh(cx);
                        // The old dialog navigates back to the list when the
                        // manage screen shows the removed project
                        // (`router.history.back()`).
                        if view
                            .manage
                            .as_ref()
                            .is_some_and(|manage| manage.project_path == project_path)
                        {
                            view.manage = None;
                            cx.notify();
                        }
                    }
                    Ok(TauriRemoveProjectResult::DirectoryRemovalFailed { message }) => {
                        if let Some(ProjectDialog::Remove(state)) = &mut view.dialog {
                            state.pending = false;
                            state.directory_removal_error = Some(message);
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        view.dialog = None;
                        view.push_thrown_error(err, cx);
                        view.refresh(cx);
                    }
                })
            });
        })
        .detach();
    }

    /// "Reset" — clears the display name (the old mutation's `clear`).
    pub(crate) fn rename_reset(&mut self, cx: &mut Context<Self>) {
        self.rename_mutate(String::new(), true, cx);
    }

    /// "Save" — sets the trimmed display name.
    pub(crate) fn rename_save(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Rename(state)) = &self.dialog else {
            return;
        };
        let trimmed = state.name.trim().to_string();
        self.rename_mutate(trimmed, false, cx);
    }

    /// The rename mutation — the old `changeDisplayName`: the core calls
    /// are fire-and-forget (the old UI never awaits them), so the dialog
    /// closes, toasts, and refetches immediately; a core failure only logs
    /// (the old rejection went unhandled).
    fn rename_mutate(&mut self, new_name: String, clear: bool, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Rename(state)) = &self.dialog else {
            return;
        };
        let project_path = state.project_path.clone();
        // The old rule: clearing, blanking, or re-typing the directory name
        // all reset the display name.
        let clear =
            clear || new_name.is_empty() || new_name == dialogs::name_from_path(&project_path);
        let env = self.env.clone();
        let manage_path = project_path.clone();
        spawn_foreground(&self.env, cx, async move |_view, _cx| {
            let result = if clear {
                clear_display_name(&env.io, project_path.clone()).await
            } else {
                set_display_name(&env.io, project_path.clone(), new_name.clone()).await
            };
            if let Err(err) = result {
                log::error!("failed to change the project display name: {err:?}");
            }
        })
        .detach();
        self.dialog = None;
        self.push_toast(
            ToastKind::Success,
            self.tr("projects:toast:project display name changed"),
            cx,
        );
        self.refresh(cx);
        // The old manage entry invalidates the project's details after the
        // dialog closes (the manage header reads `display_name` from them);
        // the manage screen reloads when it shows the renamed project.
        if let Some(manage) = &mut self.manage
            && manage.project_path == manage_path
        {
            manage.load(cx);
        }
    }

    /// "Create" — starts the copy (the old `copyProject`: the copying
    /// dialog takes over and the core copy runs with progress events).
    pub(crate) fn copy_create(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Copy(state)) = &self.dialog else {
            return;
        };
        if !dialogs::copy_create_enabled(&state.check) {
            return;
        }
        let project_path = state.project_path.clone();
        let name = state.name_raw.trim().to_string();
        let new_path = state.location.join(&name);
        let new_path = new_path.to_string_lossy().into_owned();
        let old_name = dialogs::name_from_path(&project_path);
        // The manage entry navigates to the copy on success; the list
        // entry stays where it is (the old `navigate?` parameter).
        let navigate_on_success = state.navigate_on_success;
        // The old flow: the name dialog closes and the copying dialog
        // opens with the initial `{proceed: 0, total: 1}` progress.
        if let Some(ProjectDialog::Copy(state)) = &mut self.dialog {
            state.copying = Some(dialogs::CopyingState {
                proceed: 0,
                total: 1,
            });
        }
        let (progress_tx, mut progress_rx) =
            tokio::sync::mpsc::unbounded_channel::<TauriCopyProjectProgress>();
        let env = self.env.clone();
        cx.notify();

        // The progress drain: adopt an event only when it is not behind
        // (the old `setProgress` rule).
        cx.spawn(async move |view, cx| {
            while let Some(progress) = progress_rx.recv().await {
                let Some(strong) = view.upgrade() else {
                    return;
                };
                cx.update(|app| {
                    strong.update(app, |view, cx| {
                        let Some(ProjectDialog::Copy(state)) = &mut view.dialog else {
                            return;
                        };
                        let Some(copying) = &mut state.copying else {
                            return;
                        };
                        if progress.proceed() >= copying.proceed {
                            copying.proceed = progress.proceed();
                            copying.total = progress.total();
                            cx.notify();
                        }
                    })
                });
            }
        })
        .detach();

        spawn_foreground(&self.env, cx, async move |view, cx| {
            let result = copy_project(
                &env.settings,
                &env.io,
                &project_path,
                &new_path,
                move |progress| {
                    let _ = progress_tx.send(progress);
                },
            )
            .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match result {
                    Ok(_) => {
                        view.dialog = None;
                        let (title, runs) = view.tr_rich(
                            "projects:toast:successfully copied project",
                            &Values::new().var("name", old_name),
                        );
                        view.push_rich_toast(ToastKind::Success, title, Some(runs), cx);
                        // The old mutation invalidates the project-list
                        // query; the manage navigation remounts the
                        // manage screen, whose load refetches the
                        // project's details.
                        view.refresh(cx);
                        if navigate_on_success {
                            // The old `navigate({replace: true, to:
                            // "/projects/manage", search: {projectPath:
                            // newPath}})`.
                            view.open_manage(new_path, cx);
                        }
                    }
                    Err(err) => {
                        // The old `dialog.error` rejected with no catch —
                        // the dialog froze. Surface the error and close
                        // instead (documented deviation).
                        view.dialog = None;
                        view.push_thrown_error(err, cx);
                    }
                })
            });
        })
        .detach();
    }

    /// Opens the standalone backup dialog — the old manage menu's
    /// "Make Backup" item (`openSingleDialog(BackupProjectDialog, {
    /// projectPath })`, no header): the backup task rides the
    /// background.rs plumbing; the wake loop drains its events onto the
    /// dialog (#013's copy-flow pattern).
    pub(crate) fn open_backup_dialog(&mut self, project_path: String, cx: &mut Context<Self>) {
        self.dialog = Some(ProjectDialog::Backup(dialogs::BackupDialogState {
            project_path: project_path.clone(),
            progress: standalone::BackupProgress::initial(),
            operation: None,
        }));
        let env = self.env.clone();
        let tokio = env.tokio.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        // The task lifecycle events need their own sender clone: the
        // backup's progress sender rides into the future.
        let tx_task = tx.clone();
        let cancel = CancelToken::new();
        let future = async move {
            standalone::run_standalone_backup(
                &env.settings,
                &env.config,
                &env.io,
                &project_path,
                &tx,
            )
            .await
        };
        if let Some(ProjectDialog::Backup(state)) = &mut self.dialog {
            state.operation = Some(spawn_task(&tokio, &tx_task, &cancel, future));
        }
        // The wake loop: progress snapshots adopt into the dialog's
        // state; completion closes the dialog and raises the outcome
        // toast. A canceled backup aborts the worker — no finished event
        // arrives; the cancel handler owns that close + toast.
        cx.spawn(async move |view, cx| {
            while let Some(event) = rx.recv().await {
                let Some(strong) = view.upgrade() else {
                    return;
                };
                cx.update(|app| {
                    strong.update(app, |view, cx| match event {
                        TaskEvent::Started => {}
                        TaskEvent::Progress(snapshot) => {
                            if let Some(ProjectDialog::Backup(state)) = &mut view.dialog {
                                state.progress.adopt(snapshot);
                                cx.notify();
                            }
                        }
                        TaskEvent::Finished(result) => {
                            // A completion racing the cancel finds the
                            // dialog gone: drop the event (the old
                            // listener unregistered after the first
                            // resolution).
                            if !matches!(view.dialog, Some(ProjectDialog::Backup(_))) {
                                return;
                            }
                            view.dialog = None;
                            match result {
                                Ok(archive_path) => view.push_backup_outcome_toast(
                                    standalone::StandaloneBackupOutcome::Succeeded(archive_path),
                                    cx,
                                ),
                                Err(err) => view.push_backup_outcome_toast(
                                    standalone::StandaloneBackupOutcome::Failed(err),
                                    cx,
                                ),
                            }
                        }
                    })
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Cancels the running standalone backup (the dialog's Cancel):
    /// aborts the worker (the old cancel listener emitted `cancelled` +
    /// `handle.abort()`) and closes the dialog with the canceled toast —
    /// the old promise resolved `"cancelled"` → toastNormal + close, with
    /// no query invalidation (the backup changes no project state).
    pub(crate) fn cancel_backup_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::Backup(state)) = &mut self.dialog else {
            return;
        };
        if let Some(operation) = &state.operation {
            operation.cancel();
        }
        self.dialog = None;
        // The single completion-toast source: the outcome mapping owns
        // every branch (the contract's Cancelled).
        self.push_backup_outcome_toast(standalone::StandaloneBackupOutcome::Cancelled, cx);
    }

    /// Raises the standalone backup's completion toast — the old dialog's
    /// `!header` branch via [`standalone::backup_completion_toast`]. The
    /// keys carry no markup in any locale, so the toast title is plain
    /// text; `Failed` has no plain toast — the old `dialog.error`
    /// rejection surfaces as the thrown-error toast. Success, cancel and
    /// failure all route through here: one toast source per outcome.
    fn push_backup_outcome_toast(
        &mut self,
        outcome: standalone::StandaloneBackupOutcome,
        cx: &mut Context<Self>,
    ) {
        let toast = standalone::backup_completion_toast(&outcome);
        let Some((kind, key, name)) = toast else {
            if let standalone::StandaloneBackupOutcome::Failed(err) = outcome {
                self.push_thrown_error(err, cx);
            }
            return;
        };
        let title = match name {
            Some(name) => self
                .env
                .locales
                .t(self.language, key, &Values::new().var("name", name))
                .into_owned(),
            None => self.tr(key).to_string(),
        };
        self.push_toast(kind, title, cx);
    }

    /// The Open Unity button's click — the old `openUnityWithUpdateList`:
    /// resolve the versions + the saved selection, then launch or open a
    /// dialog. Guarded against double clicks.
    pub(crate) fn open_unity_clicked(
        &mut self,
        project_path: String,
        unity_version: Option<String>,
        unity_revision: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.open_unity_guard_active(&project_path) {
            return;
        }
        self.arm_open_unity_guard(project_path.clone(), cx);
        let Some(unity_version) = unity_version else {
            // The old `unityVersion == null` guard.
            self.push_toast(
                ToastKind::Error,
                self.tr("projects:toast:invalid project unity version"),
                cx,
            );
            return;
        };
        let env = self.env.clone();
        let flow_path = project_path.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            // The old `Promise.all([environmentUnityVersions,
            // projectGetUnityPath])` — sequential here; both are local
            // reads.
            let versions = get_unity_versions(&env.io).await;
            let selected = get_unity_path(&env.io, project_path.clone()).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    view.continue_open_unity(
                        flow_path,
                        unity_version,
                        unity_revision,
                        versions,
                        selected,
                        cx,
                    )
                })
            });
        })
        .detach();
    }

    /// Continues the open-Unity flow with the resolved data — the old
    /// `openUnity`'s post-`Promise.all` half. When the search misses an
    /// exact match and a Unity Hub update is in progress, waits for it
    /// (the old `environmentIsLoadingFromUnityHubInProgress` /
    /// `environmentWaitForUnityHubUpdate` branch) before resolving.
    fn continue_open_unity(
        &mut self,
        project_path: String,
        unity_version: String,
        unity_revision: Option<String>,
        versions: Result<TauriUnityVersions, RustError>,
        selected: Result<Option<String>, RustError>,
        cx: &mut Context<Self>,
    ) {
        let installations = match versions {
            Err(_) => {
                // The old defensive `unityVersions == null` branch.
                let (title, runs) = self.tr_rich(
                    "projects:toast:match version unity not found",
                    &Values::new().var("unity", unity_version.clone()),
                );
                self.push_rich_toast(ToastKind::Error, title, Some(runs), cx);
                self.finish_open_unity(cx);
                return;
            }
            Ok(versions) => versions.unity_paths,
        };
        // The old `Promise.all` rejects on either error; a selection
        // error reads as "no saved selection".
        let selected = selected.ok().flatten();
        let found = unity::find_unity_to_open(&installations, &unity_version);

        // The old hub-loading wait fires only when the search did not find
        // an exact match (`found?.type !== "exact"`): while a Unity Hub
        // update is in progress, toast, wait for it, refetch the versions
        // and search once more; otherwise resolve with the current found.
        if matches!(found, Some(unity::FoundUnity::Exact { .. })) {
            self.resolve_open_unity(
                project_path,
                unity_version,
                unity_revision,
                selected,
                found,
                cx,
            );
            return;
        }

        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            if !env
                .unity_hub_update
                .is_loading_from_unity_hub_in_progress()
                .await
            {
                // Not updating: resolve with the current search result.
                let Some(strong) = view.upgrade() else {
                    return;
                };
                cx.update(|app| {
                    strong.update(app, |view, cx| {
                        view.resolve_open_unity(
                            project_path,
                            unity_version,
                            unity_revision,
                            selected,
                            found,
                            cx,
                        );
                    })
                });
                return;
            }

            // The old `toastNormal(tc("projects:toast:loading unity from
            // unity hub"))` before the wait.
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    view.push_toast(
                        ToastKind::Normal,
                        view.tr("projects:toast:loading unity from unity hub"),
                        cx,
                    );
                })
            });

            // The old `await environmentWaitForUnityHubUpdate()`, then one
            // refetch and re-search.
            env.unity_hub_update.wait_for_unity_path_update().await;
            let versions = get_unity_versions(&env.io).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match versions {
                    Ok(versions) => {
                        let found =
                            unity::find_unity_to_open(&versions.unity_paths, &unity_version);
                        view.resolve_open_unity(
                            project_path,
                            unity_version,
                            unity_revision,
                            selected,
                            found,
                            cx,
                        );
                    }
                    Err(_) => {
                        // The old refetch's rejection propagates
                        // unhandled; surface it like the initial versions
                        // error instead (documented deviation).
                        let (title, runs) = view.tr_rich(
                            "projects:toast:match version unity not found",
                            &Values::new().var("unity", unity_version),
                        );
                        view.push_rich_toast(ToastKind::Error, title, Some(runs), cx);
                        view.finish_open_unity(cx);
                    }
                })
            });
        })
        .detach();
    }

    /// Resolves the open-Unity flow with the search result — the old
    /// `openUnity`'s post-wait tail: a miss without revision toasts, a
    /// miss with a revision opens the install dialog, an exact match
    /// launches, an alternative match asks about the revision.
    fn resolve_open_unity(
        &mut self,
        project_path: String,
        unity_version: String,
        unity_revision: Option<String>,
        selected_path: Option<String>,
        found: Option<unity::FoundUnity>,
        cx: &mut Context<Self>,
    ) {
        match found {
            None => {
                // If there is revision information, we can ask unity hub
                // for install (the old `found == null` branch).
                match unity_revision {
                    None => {
                        let (title, runs) = self.tr_rich(
                            "projects:toast:match version unity not found",
                            &Values::new().var("unity", unity_version),
                        );
                        self.push_rich_toast(ToastKind::Error, title, Some(runs), cx);
                        self.finish_open_unity(cx);
                    }
                    Some(revision) => {
                        self.unity_flow = Some(unity::UnityFlow {
                            project_path: project_path.clone(),
                            selected_path,
                            installations: Vec::new(),
                            expected_version: unity_version.clone(),
                        });
                        self.dialog = Some(ProjectDialog::UnityInstall(
                            dialogs::UnityInstallDialogState {
                                expected_version: unity_version,
                                revision: Some(revision),
                                rechecking: false,
                                not_found: false,
                            },
                        ));
                        cx.notify();
                    }
                }
            }
            Some(unity::FoundUnity::Exact { installations }) => {
                self.launch_with_installations(project_path, selected_path, installations, cx);
            }
            Some(unity::FoundUnity::Alternative {
                alternative_version,
                installations,
            }) => {
                self.open_unity_ask_revision(
                    project_path,
                    selected_path,
                    installations,
                    unity_version,
                    alternative_version,
                );
                cx.notify();
            }
        }
    }

    /// The old `askForChina`'s dialog construction, shared by the launch
    /// paths: the flow keeps the request, the dialog offers the China
    /// alternative. Callers notify.
    fn open_unity_ask_revision(
        &mut self,
        project_path: String,
        selected_path: Option<String>,
        installations: Vec<unity::UnityInstallation>,
        expected_version: String,
        alternative_version: String,
    ) {
        // The China dialog when the requested version lacks the China
        // increment.
        let china = vrc_get_vpm::version::UnityVersion::parse(&expected_version)
            .and_then(|version| version.china_increment())
            .is_none();
        self.unity_flow = Some(unity::UnityFlow {
            project_path,
            selected_path,
            installations,
            expected_version: expected_version.clone(),
        });
        self.dialog = Some(ProjectDialog::UnityAskRevision(
            dialogs::UnityAskRevisionDialogState {
                expected_version,
                alternative_version,
                china,
            },
        ));
    }

    /// Saving or clearing a preference can overlap the launch. Run the
    /// write on Tokio so it never holds a runtime guard across a GPUI await.
    fn save_editor_choice(&self, project_path: String, editor: Option<String>) {
        let io = self.env.io.clone();
        self.env.tokio.spawn(async move {
            if let Err(err) = set_unity_path(&io, project_path, editor).await {
                log::error!("failed to update the saved Unity path: {err:?}");
            }
        });
    }

    /// Launches the resolved installations — the old `openUnityWith`: a
    /// single candidate launches directly (clearing a conflicting saved
    /// selection); several prefer the saved one, and the rest open the
    /// selector dialog.
    fn launch_with_installations(
        &mut self,
        project_path: String,
        selected_path: Option<String>,
        installations: Vec<unity::UnityInstallation>,
        cx: &mut Context<Self>,
    ) {
        if installations.len() == 1 {
            let unity = &installations[0];
            if let Some(selected) = &selected_path
                && selected != &unity.path
            {
                self.save_editor_choice(project_path.clone(), None);
            }
            self.launch_unity(
                project_path,
                unity.path.clone(),
                Some(unity.version.clone()),
                cx,
            );
        } else if let Some(selected) = &selected_path
            && let Some(unity) = installations
                .iter()
                .find(|install| install.path == *selected)
        {
            self.launch_unity(
                project_path.clone(),
                unity.path.clone(),
                Some(unity.version.clone()),
                cx,
            );
        } else {
            // The old `openUnityWith` opens the selector dialog: pick one
            // of the installations, optionally saving it as the project's
            // Unity path. The tail (status invalidation + the 3s list
            // refresh) runs when the dialog resolves.
            self.dialog = Some(ProjectDialog::UnitySelector(
                dialogs::UnitySelectorDialogState {
                    project_path,
                    installations,
                    selected: None,
                    keep_using: false,
                },
            ));
            cx.notify();
            return;
        }
        self.finish_open_unity(cx);
    }

    /// Launches Unity for the project — the old `launchUnity`
    /// (`open-unity.tsx:169`): the dependency gate
    /// (`confirmUnityDependencies`), then the core launch, then the
    /// toast. A missing dependency opens the fix-up dialog instead; the
    /// launch resumes from [`Self::launch_unity_after_dependencies`]
    /// when the dialog continues.
    fn launch_unity(
        &mut self,
        project_path: String,
        unity_path: String,
        unity_version: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let missing = unity::check_dependencies(
                &env,
                &unity_path,
                unity_version.as_deref(),
                // The ordinary launch keeps the old default `false`
                // (`launchUnity` in `open-unity.tsx`).
                false,
            )
            .await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match missing {
                    None => view.launch_unity_after_dependencies(project_path, unity_path, cx),
                    Some(missing) => view.open_unity_dependency_dialog(
                        UnityDependencyOrigin::Launch { project_path },
                        unity_path,
                        unity_version,
                        missing,
                        cx,
                    ),
                })
            });
        })
        .detach();
    }

    /// The rest of `launchUnity` once `confirmUnityDependencies` passes:
    /// the core launch, then the toast.
    fn launch_unity_after_dependencies(
        &mut self,
        project_path: String,
        unity_path: String,
        cx: &mut Context<Self>,
    ) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let outcome = unity::open_unity_core(&env, &project_path, &unity_path).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match outcome {
                    Ok(true) => view.push_toast(
                        ToastKind::Normal,
                        view.tr("projects:toast:opening unity..."),
                        cx,
                    ),
                    Ok(false) => view.push_toast(
                        ToastKind::Error,
                        view.tr("projects:toast:unity already running"),
                        cx,
                    ),
                    Err(err) => view.push_thrown_error(err, cx),
                })
            });
        })
        .detach();
    }

    /// Opens the fix-up dialog (`MissingUnityDependencyDialog`,
    /// `unity-dependency.tsx:100`) for a missing dependency the launch or
    /// migration check found.
    fn open_unity_dependency_dialog(
        &mut self,
        origin: UnityDependencyOrigin,
        unity_path: String,
        unity_version: Option<String>,
        missing: MissingUnityDependency,
        cx: &mut Context<Self>,
    ) {
        self.dialog = Some(ProjectDialog::UnityDependency(
            UnityDependencyDialogState::new(origin, unity_path, unity_version, missing),
        ));
        cx.notify();
    }

    /// Seeds the fix-up dialog from the manage screen's
    /// `ManageEffect::OpenDependencyDialog` — the migration context's
    /// entry into the dialog. The origin is always
    /// [`UnityDependencyOrigin::Migration`], so the dialog's re-check
    /// threads batch mode into the dependency check (#027; UUM-104562:
    /// the Rosetta prompt is cancelled in batch mode — the check must
    /// never be skipped in the migration). The old
    /// `confirmUnityDependencies` call (`-unity-migration.tsx:129`; its
    /// `dialog.ask` at `unity-dependency.tsx:78`): the fix-up dialog is
    /// a projects-view dialog rendered above the manage screen; the flow
    /// waits behind it. No `cx.notify()`: the caller applies the effect
    /// inside `render`, whose returned UI already reflects the dialog.
    fn open_migration_dependency_dialog(
        &mut self,
        unity_path: String,
        unity_version: Option<String>,
        missing: MissingUnityDependency,
    ) {
        self.dialog = Some(ProjectDialog::UnityDependency(
            UnityDependencyDialogState::new(
                UnityDependencyOrigin::Migration,
                unity_path,
                unity_version,
                missing,
            ),
        ));
    }

    /// Check again in the original launch or migration context. Keep the
    /// Rosetta instructions in place until the check has a result.
    pub(crate) fn unity_dependency_recheck(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityDependency(state)) = self.dialog.as_mut() else {
            return;
        };
        if state.busy() {
            return;
        }
        if state.solutions().is_some() {
            state.step = DependencyStep::Initial;
        }
        let unity_path = state.unity_path.clone();
        let unity_version = state.unity_version.clone();
        let batch_mode = state.origin.batch_mode();
        let env = self.env.clone();
        state.rechecking = Some(spawn_foreground(&self.env, cx, async move |view, cx| {
            let missing =
                unity::check_dependencies(&env, &unity_path, unity_version.as_deref(), batch_mode)
                    .await;
            let _ = view.update(cx, |view, cx| {
                let Some(ProjectDialog::UnityDependency(state)) = view.dialog.as_mut() else {
                    return;
                };
                if let Some(missing) = missing {
                    state.rechecked_missing(missing);
                    cx.notify();
                } else {
                    view.unity_dependency_continue(cx);
                }
            });
        }));
        cx.notify();
    }

    /// The old `dialog.close("continue")`: `confirmUnityDependencies`
    /// returns true and the caller proceeds — the launch continues with
    /// the core open, the migration advances to its backup step.
    pub(crate) fn unity_dependency_continue(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityDependency(state)) = self.dialog.take() else {
            return;
        };
        match state.origin {
            UnityDependencyOrigin::Launch { project_path } => {
                self.launch_unity_after_dependencies(project_path, state.unity_path, cx);
            }
            UnityDependencyOrigin::Migration => {
                if let Some(manage) = self.manage.as_mut() {
                    manage.advance_after_deps(cx);
                }
            }
        }
        cx.notify();
    }

    /// The dialog's Close: the old `dialog.close("cancel")` makes
    /// `confirmUnityDependencies` return false; both call sites just
    /// `return` — the launch never happens, the migration drops silently.
    /// Only a migration-origin dialog drops the flow: the old UI's two
    /// checks are independent dialogs, so closing a launch-origin dialog
    /// must never cancel a migration in progress.
    pub(crate) fn unity_dependency_close(&mut self, cx: &mut Context<Self>) {
        let from_migration = matches!(
            &self.dialog,
            Some(ProjectDialog::UnityDependency(state))
                if matches!(state.origin, UnityDependencyOrigin::Migration)
        );
        self.dialog = None;
        if from_migration && let Some(manage) = self.manage.as_mut() {
            manage.migration = None;
        }
        cx.notify();
    }

    /// Request the macOS installer. The user still needs to complete it
    /// and explicitly recheck before continuing.
    pub(crate) fn unity_dependency_install_rosetta(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityDependency(state)) = self.dialog.as_mut() else {
            return;
        };
        if state.busy() || !matches!(state.missing, MissingUnityDependency::Rosetta) {
            return;
        }
        state.installing_rosetta = Some(spawn_foreground(&self.env, cx, async move |view, cx| {
            let result = install_rosetta().await;
            let _ = view.update(cx, |view, cx| {
                let Some(ProjectDialog::UnityDependency(state)) = view.dialog.as_mut() else {
                    return;
                };
                state.rosetta_request_finished(result.is_ok());
                if let Err(err) = result {
                    view.push_thrown_error(err, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The saved-package solution's save button — the old
    /// `Libxml2SavePackage`'s `save.mutate()` (`unity-dependency.tsx:392`):
    /// the deb or rpm command per solution; the failure toasts, the
    /// success replaces the button with the install command.
    pub(crate) fn unity_dependency_save_package(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityDependency(state)) = self.dialog.as_mut() else {
            return;
        };
        state.saving_package = Some(index);
        let is_deb = matches!(state.solution_at(index), Some(Libxml2Solution::DebPackage));
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let result = if is_deb {
                save_libxml2_deb_package().await
            } else {
                save_libxml2_rpm_package().await
            };
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| match result {
                    Ok(saved) => {
                        if let Some(ProjectDialog::UnityDependency(state)) = view.dialog.as_mut() {
                            state.saving_package = None;
                            if let Some(slot) = state.saved_packages.get_mut(index) {
                                *slot = Some(saved);
                            }
                        }
                    }
                    Err(err) => {
                        if let Some(ProjectDialog::UnityDependency(state)) = view.dialog.as_mut() {
                            state.saving_package = None;
                        }
                        // The old `onError: toastThrownError`.
                        view.push_thrown_error(err, cx);
                    }
                })
            });
        })
        .detach();
    }

    /// The bundled solution's "Use Bundled" — the old button
    /// (`unity-dependency.tsx:305`): "Unity is launched with the bundled
    /// one only if this is saved" — the continue runs only when the save
    /// succeeded.
    pub(crate) fn unity_dependency_use_bundled(&mut self, cx: &mut Context<Self>) {
        self.set_libxml2_action(Libxml2MissingAction::UseBundled, true, cx);
    }

    /// The libxml2 body's "Continue and Don't Ask Again" — the old
    /// button (`unity-dependency.tsx:139`): "Unity can be launched as-is
    /// even if saving failed" — the continue runs regardless of the
    /// save's outcome.
    pub(crate) fn unity_dependency_always_continue(&mut self, cx: &mut Context<Self>) {
        self.set_libxml2_action(Libxml2MissingAction::Ignore, false, cx);
    }

    /// The old `setLibxml2MissingAction` (`unity-dependency.tsx:87`):
    /// the save; its failure toasts (the old helper's `catch`), and the
    /// caller continues per `continue_only_on_success`.
    fn set_libxml2_action(
        &mut self,
        action: Libxml2MissingAction,
        continue_only_on_success: bool,
        cx: &mut Context<Self>,
    ) {
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            let result = set_libxml2_missing_action(&env, action).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    if let Err(err) = result {
                        view.push_thrown_error(err, cx);
                        if continue_only_on_success {
                            // The old `if (await setLibxml2MissingAction(…))`
                            // keeps the dialog open on a failed save.
                            cx.notify();
                            return;
                        }
                    }
                    view.unity_dependency_continue(cx);
                })
            });
        })
        .detach();
    }

    /// The accordion item's toggle — radix `collapsible`: clicking the
    /// open item closes it.
    pub(crate) fn unity_dependency_toggle_solution(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(ProjectDialog::UnityDependency(state)) = self.dialog.as_mut() {
            state.accordion_open = if state.accordion_open == Some(index) {
                None
            } else {
                Some(index)
            };
        }
        cx.notify();
    }

    /// Finishes the open-Unity flow — the old
    /// `openUnityWithUpdateList`'s tail: the Unity status queries
    /// invalidate now, the project list 3s later.
    pub(crate) fn finish_open_unity(&mut self, cx: &mut Context<Self>) {
        self.unity_statuses.clear();
        self.poll_unity_statuses(cx);
        cx.notify();
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| strong.update(app, |view, cx| view.refresh(cx)));
        })
        .detach();
    }

    /// The Unity selector's "Continue" — the old `openUnityWith`'s
    /// selection tail: optionally save the pick as the project's Unity
    /// path (fire-and-forget), then launch the found installation.
    pub(crate) fn unity_selector_continue(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnitySelector(state)) = &self.dialog else {
            return;
        };
        let project_path = state.project_path.clone();
        let keep_using = state.keep_using;
        let selected = state.selected.clone();
        let launch = dialogs::unity_selector_launch(&state.installations, selected.as_deref());
        self.dialog = None;
        let Some(selected) = selected else {
            return;
        };
        if keep_using {
            self.save_editor_choice(project_path.clone(), Some(selected));
        }
        if let Some((unity_path, unity_version)) = launch {
            self.launch_unity(project_path, unity_path, unity_version, cx);
        }
        // The old tail: the status queries invalidate, the list refetches
        // 3s later.
        self.finish_open_unity(cx);
    }

    /// The "Bring To Front" button — the old `bringUnityToFront`.
    pub(crate) fn bring_unity_to_front_clicked(
        &mut self,
        project_path: String,
        cx: &mut Context<Self>,
    ) {
        if self.open_unity_guard_active(&project_path) {
            return;
        }
        self.arm_open_unity_guard(project_path.clone(), cx);
        let env = self.env.clone();
        let path = PathBuf::from(project_path);
        cx.spawn(async move |view, cx| {
            // The old GUI ran this through a tokio command; the window
            // enumeration blocks, so it lands on the runtime's blocking
            // pool instead of the UI executor.
            let state = env.unity_state.clone();
            let joined = env
                .tokio
                .spawn_blocking(move || state.bring_unity_to_front(&path))
                .await;
            let result = match joined {
                Ok(result) => result,
                Err(err) => {
                    log::error!("the bring-to-front task failed: {err}");
                    return;
                }
            };
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    match result {
                        Ok(result) => {
                            let (_focus_self, toast) = unity::map_bring_to_front_result(result);
                            // The old re-focuses the ALCOM window
                            // (`getCurrentWindow().setFocus()`); the gpui
                            // click already keeps it focused — residual.
                            if let Some((kind, key)) = toast {
                                view.push_toast(kind, view.tr(key), cx);
                            }
                        }
                        Err(err) => {
                            // The old rejection went unhandled.
                            log::error!("failed to bring Unity to front: {err}");
                        }
                    }
                    // The old `finally`: invalidate the Unity status
                    // queries.
                    view.unity_statuses.clear();
                    view.poll_unity_statuses(cx);
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// "Open Unity Hub" — the old `utilOpenUrlNocheck` with the
    /// `unityhub://` install link.
    pub(crate) fn unity_install_open_hub(&mut self, _cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityInstall(state)) = &self.dialog else {
            return;
        };
        let Some(revision) = &state.revision else {
            return;
        };
        let link = format!("unityhub://{}/{}", state.expected_version, revision);
        if let Err(err) = os::open_that(link.as_str()) {
            log::error!("failed to open Unity Hub: {err}");
        }
    }

    /// "Check Installation" — the old `useRecheckUnity`: refreshes the
    /// installed-version list from Unity Hub, refetches, and a found
    /// version continues the flow like a fresh search.
    pub(crate) fn unity_install_recheck(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectDialog::UnityInstall(state)) = &mut self.dialog else {
            return;
        };
        if state.rechecking {
            return;
        }
        state.rechecking = true;
        state.not_found = false;
        let expected_version = state.expected_version.clone();
        cx.notify();
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            // The old `useRecheckUnity`'s first step:
            // `environmentUpdateUnityPathsFromUnityHub` — its outcome is
            // ignored, but a rejection surfaces via `toastThrownError`.
            if let Err(err) = env
                .unity_hub_update
                .update(&env.settings, &env.config, &env.io)
                .await
            {
                let Some(strong) = view.upgrade() else {
                    return;
                };
                cx.update(|app| {
                    strong.update(app, |view, cx| {
                        // The old mutation settled: the button
                        // re-enables; the dialog stays.
                        if let Some(ProjectDialog::UnityInstall(state)) = &mut view.dialog {
                            state.rechecking = false;
                        }
                        view.push_thrown_error(err.into(), cx);
                        cx.notify();
                    })
                });
                return;
            }
            // The old refetch of the (now refreshed) version list.
            let versions = get_unity_versions(&env.io).await;
            let Some(strong) = view.upgrade() else {
                return;
            };
            cx.update(|app| {
                strong.update(app, |view, cx| {
                    // The re-check finished: the button re-enables.
                    if let Some(ProjectDialog::UnityInstall(state)) = &mut view.dialog {
                        state.rechecking = false;
                    }
                    match versions {
                        Ok(versions) => {
                            match unity::find_unity_to_open(
                                &versions.unity_paths,
                                &expected_version,
                            ) {
                                Some(found) => {
                                    // The old closes the dialog with the
                                    // found result; the flow continues.
                                    view.dialog = None;
                                    let Some(unity::UnityFlow {
                                        project_path,
                                        selected_path,
                                        ..
                                    }) = view.unity_flow.take()
                                    else {
                                        return;
                                    };
                                    match found {
                                        unity::FoundUnity::Exact { installations } => {
                                            view.launch_with_installations(
                                                project_path,
                                                selected_path,
                                                installations,
                                                cx,
                                            );
                                        }
                                        unity::FoundUnity::Alternative {
                                            alternative_version,
                                            installations,
                                        } => {
                                            view.open_unity_ask_revision(
                                                project_path,
                                                selected_path,
                                                installations,
                                                expected_version,
                                                alternative_version,
                                            );
                                        }
                                    }
                                }
                                None => {
                                    if let Some(ProjectDialog::UnityInstall(state)) =
                                        &mut view.dialog
                                    {
                                        state.not_found = true;
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            // The old `onError`: toast, dialog stays.
                            view.push_thrown_error(err, cx);
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// "Close" — the old `dialog.close(null)`: the flow stops (the old
    /// `openUnityWithUpdateList` still invalidates afterwards).
    pub(crate) fn unity_install_close(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.unity_flow = None;
        self.finish_open_unity(cx);
    }

    /// The alternative-found dialog's buttons — the old
    /// `useAlternative`: launch with the alternative's installations, or
    /// stop (the flow still finishes).
    pub(crate) fn unity_ask_revision_choose(
        &mut self,
        use_alternative: bool,
        cx: &mut Context<Self>,
    ) {
        let flow = self.unity_flow.take();
        self.dialog = None;
        if use_alternative {
            if let Some(unity::UnityFlow {
                project_path,
                selected_path,
                installations,
                ..
            }) = flow
            {
                self.launch_with_installations(project_path, selected_path, installations, cx);
            }
        } else {
            self.finish_open_unity(cx);
        }
        cx.notify();
    }

    /// The row menu's "open directory" — the old `utilOpen(path,
    /// ErrorIfNotExists)`: the OS file manager opens the project.
    pub(crate) fn menu_open_directory(&self, project_path: String) {
        if !Path::new(project_path.as_str()).exists() {
            log::warn!("project directory does not exist: {project_path}");
            return;
        }
        if let Err(err) = os::open_that(project_path.as_str()) {
            log::error!("failed to open the project directory: {err}");
        }
    }

    /// Cycles the UI language like the old UI's dev switcher (Ctrl+L /
    /// Cmd+L; Shift reverses): the view updates immediately, and the new
    /// language persists through the GUI config — the old UI's
    /// `cycleLanguage` → `environmentSetLanguage` equivalent.
    fn cycle_language(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.language = self.language.next(delta);
        let code = self.language.code().to_string();
        log::info!("language switched to {code}");
        cx.notify();

        self.write_preferences(cx, move |config| config.language = code);
    }

    /// Translates one key with no interpolation values.
    pub(crate) fn tr(&self, key: &'static str) -> SharedString {
        self.env
            .locales
            .t(self.language, key, &Values::new())
            .into_owned()
            .into()
    }

    /// Queue mutations in input order on Tokio. Holding an enter guard across
    /// awaits on the foreground executor can unwind guards out of order. The
    /// completion channel also releases the next save if an earlier save fails.
    fn write_preferences(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut alcom_core::config::GuiConfig) + Send + 'static,
    ) {
        let (done, wait) = tokio::sync::oneshot::channel();
        let previous = self.preference_write.replace(wait);
        let config = self.env.config.clone();
        let task = self.env.tokio.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            let mut config = config.load_mut().await?;
            change(&mut config);
            let result = config.save().await;
            let _ = done.send(());
            result
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            if !matches!(result, Ok(Ok(()))) {
                log::error!("Failed to save preferences: {result:?}");
                let _ = view.update(cx, |view, cx| {
                    view.push_toast(ToastKind::Error, "Could not save preferences", cx)
                });
            }
        })
        .detach();
    }

    fn persist_sorting(&mut self, cx: &mut Context<Self>) {
        let value = self.sorting.as_config();
        self.library.reset_scroll();
        self.write_preferences(cx, move |config| config.project_sorting = value);
    }

    /// The current view mode's config string (`"List"`/`"Grid"`).
    pub fn view_mode(&self) -> String {
        self.view_mode.as_config().to_string()
    }

    /// The current sorting config string.
    pub fn sorting(&self) -> String {
        self.sorting.as_config()
    }

    /// The effective theme mode.
    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_state.mode()
    }

    /// Flips the view mode (List ↔ Grid) and persists it — the old UI's
    /// `setViewMode` header toggle.
    fn toggle_view_mode(&mut self, cx: &mut Context<Self>) {
        self.view_mode = self.view_mode.toggle();
        log::info!("project view mode: {}", self.view_mode.as_config());
        cx.notify();
        let value = self.view_mode.as_config().to_owned();
        self.write_preferences(cx, move |config| config.project_view_mode = value);
    }

    /// Selects a sorting key (reversing it when it is already active) and
    /// persists — the old UI's `setSorting` header click.
    pub(crate) fn set_sorting_key(&mut self, key: listing::SortingKey, cx: &mut Context<Self>) {
        self.sorting = listing::toggle_sorting(self.sorting, key);
        log::info!("project sorting: {}", self.sorting.as_config());
        cx.notify();
        self.persist_sorting(cx);
    }

    /// Switches the grid's sorting key, keeping the current direction —
    /// the old grid card's sort select.
    pub(crate) fn set_grid_sorting_key(
        &mut self,
        key: listing::SortingKey,
        cx: &mut Context<Self>,
    ) {
        self.sorting = listing::grid_sorting_key_change(self.sorting, key);
        log::info!("project sorting: {}", self.sorting.as_config());
        cx.notify();
        self.persist_sorting(cx);
    }

    /// Flips the grid's sorting direction — the old grid card's arrow.
    pub(crate) fn toggle_grid_order(&mut self, cx: &mut Context<Self>) {
        self.sorting = listing::grid_toggle_order(self.sorting);
        log::info!("project sorting: {}", self.sorting.as_config());
        cx.notify();
        self.persist_sorting(cx);
    }

    /// Flips a project's favorite optimistically, persists it through the
    /// core, and reverts the flip when the core call fails — the old UI's
    /// `FavoriteStarButton` (its refetch-on-error equivalent).
    pub(crate) fn toggle_favorite(&mut self, project_path: &str, cx: &mut Context<Self>) {
        let ProjectListState::Loaded(projects) = &mut self.state else {
            return;
        };
        let Some(current) = projects
            .projects()
            .iter()
            .find(|project| project.path() == project_path)
        else {
            return;
        };
        let next = !current.favorite();
        if !projects.set_favorite(project_path, next) {
            return;
        }
        log::info!("project favorite toggled: {project_path} -> {next}");
        cx.notify();

        let io = self.env.io.clone();
        let path = project_path.to_string();
        let task = self
            .queue_project_list_job(async move { set_favorite_project(&io, &path, next).await });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            if !matches!(result, Ok(Ok(()))) {
                log::error!("failed to persist favorite: {result:?}");
                // Re-read after all queued writes. Reverting a single flip
                // could undo a later click on the same project.
                let _ = view.update(cx, |view, cx| view.refresh(cx));
            }
        })
        .detach();
    }

    /// Sets the search query, re-filtering the visible projects.
    fn set_search_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        self.search_query = query.to_string();
        self.library.reset_scroll();
        cx.notify();
    }

    /// Sets the manage screen's search query (ticket #014): the row fold
    /// re-derives from the query at render time.
    fn set_manage_search(&mut self, query: &str, cx: &mut Context<Self>) {
        if let Some(manage) = self.manage.as_mut() {
            self.library.query_selected = false;
            manage.search = query.to_string();
            manage.reset_package_scroll();
        }
        cx.notify();
    }

    /// Sets the log screen's search query (ticket #018): the visible
    /// entries re-filter at render time (the old `logsShown` memo).
    fn set_log_search(&mut self, query: &str, cx: &mut Context<Self>) {
        if let Some(logs) = self.logs.as_mut() {
            self.library.query_selected = false;
            logs.set_search(query);
        }
        cx.notify();
    }

    /// The projects the list shows: search-filtered and sorting-ordered
    /// (`sortSearchProjects`), favorites floating to the top.
    fn visible_projects(&self) -> Vec<&TauriProject> {
        match &self.state {
            ProjectListState::Loaded(projects) => {
                listing::sort_search_projects(projects.projects(), &self.search_query, self.sorting)
            }
            _ => Vec::new(),
        }
    }

    /// The mismatch dialog's open state.
    pub fn mismatch_open(&self) -> Option<bool> {
        self.mismatch_open
    }

    /// The mismatch dialog's keep set.
    pub fn keep_projects(&self) -> Vec<String> {
        self.keep_projects.clone()
    }

    /// Toggles one project in the mismatch dialog's keep set. The callers
    /// (the dialog's check cells) notify; the state itself needs no context.
    pub(crate) fn toggle_mismatch_keep(&mut self, project_path: &str) {
        if let Some(index) = self
            .keep_projects
            .iter()
            .position(|path| path == project_path)
        {
            self.keep_projects.remove(index);
        } else {
            self.keep_projects.push(project_path.to_string());
        }
    }

    /// "Check later" closes the dialog but keeps it closed — the old UI's
    /// `setMismatchOpen(false)`.
    pub(crate) fn check_later_mismatch(&mut self, cx: &mut Context<Self>) {
        self.mismatch_open = Some(false);
        log::info!("mismatch dialog: check later");
        cx.notify();
    }

    /// "Apply changes" runs the core fix with the keep set split four ways
    /// (the old `-project-list-mismatch.tsx`): VCC-only paths restore from
    /// the litedb when kept and get removed when not; ALCOM-only paths the
    /// same against sqlite. The old UI settles the dialog in `onSettled`
    /// whatever the outcome: close it, drop the keep set, and invalidate
    /// the list.
    pub(crate) fn apply_mismatch(&mut self, cx: &mut Context<Self>) {
        let ProjectListState::Loaded(projects) = &self.state else {
            return;
        };
        let keeps = &self.keep_projects;
        let litedb: Vec<String> = projects
            .only_in_vcc()
            .iter()
            .map(|project| project.path().to_string())
            .collect();
        let sqlite: Vec<String> = projects
            .only_in_vrc_get()
            .iter()
            .map(|project| project.path().to_string())
            .collect();
        let restore_from_litedb: Vec<String> = litedb
            .iter()
            .filter(|path| keeps.contains(path))
            .cloned()
            .collect();
        let restore_from_sqlite: Vec<String> = sqlite
            .iter()
            .filter(|path| keeps.contains(path))
            .cloned()
            .collect();
        let remove_from_litedb: Vec<String> = litedb
            .iter()
            .filter(|path| !keeps.contains(path))
            .cloned()
            .collect();
        let remove_from_sqlite: Vec<String> = sqlite
            .iter()
            .filter(|path| !keeps.contains(path))
            .cloned()
            .collect();

        log::info!("mismatch dialog: applying the keep set");
        let env = self.env.clone();
        spawn_foreground(&self.env, cx, async move |view, cx| {
            match fix_project_list_mismatch(
                &env.settings,
                &env.io,
                &restore_from_litedb,
                &restore_from_sqlite,
                &remove_from_litedb,
                &remove_from_sqlite,
            )
            .await
            {
                Ok(()) => log::info!("mismatch resolved through the core"),
                Err(err) => {
                    log::error!("failed to apply the mismatch resolution: {err:?}")
                }
            }
            if let Some(view) = view.upgrade() {
                cx.update(|app| {
                    view.update(app, |view, cx| {
                        view.mismatch_open = None;
                        view.keep_projects.clear();
                        view.refresh(cx);
                    });
                });
            }
        })
        .detach();
    }

    /// Opens the row context menu at `position` for `project_path` — the
    /// old row/grid ellipsis menus. The single-open coordinator closes
    /// the screen's other menus (the old radix menus dismiss each other).
    pub(crate) fn open_project_menu(
        &mut self,
        project_path: String,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.library.menu = None;
        self.create_menu_open = false;
        self.grid_sort_menu_open = false;
        self.open_menu = Some((project_path, position));
        cx.notify();
    }

    /// The header navbar (the old `HNavBar`): the card holding the title,
    /// the refresh button, the search field, the view-mode toggle, and the
    /// create buttons.
    fn navbar(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme_state.theme();
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let locales = &self.env.locales;
        let language = self.language;

        let search_fh = self
            .search_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        // The old `isLoading || inProgress`: the initial load, a refetch,
        // or a background sync.
        let loading =
            matches!(self.state, ProjectListState::Loading) || self.refreshing || self.in_progress;

        // `HNavBarText`: `-me-2 h-9 px-3` wrapping the bold title; the
        // negative right margin pulls the refresh button 8px closer.
        let title = div()
            .mr(px(-8.0))
            .h(spacing.h_9)
            .px(spacing.sp_3)
            .flex()
            .items_center()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(theme.typography.base)
                    .child(self.tr("projects")),
            );

        // The refresh button: the ghost icon button, disabled while
        // loading. 16px — the old button base rule forces `size-4` on
        // svgs without a `size-*` class, beating the icon's `w-5 h-5`.
        // The old tooltip has no gpui equivalent yet (residual).
        let refresh = Button::icon_only("alcom-projects-refresh")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Icon)
            .icon(
                ButtonIcon::new(
                    svg_bytes(Icon::RefreshCw, colors.accent_foreground),
                    px(16.0),
                    colors.accent_foreground,
                )
                // The old `animate-spin` while fetching.
                .spinning(loading),
            )
            .disabled(loading)
            .on_click(cx.listener(|this, _event, _window, cx| this.refresh(cx)))
            // `HNavBarButton size="icon"` (index.tsx:235-241):
            // `compact:size-9`.
            .navbar()
            .build(theme);

        // The view-mode toggle: hand-built because the old button's
        // icon-text spacing is the base `gap-2` plus the label's `ml-2`
        // (16px total), while the kit button's icon-label gap is 8px only.
        let grid = self.view_mode == listing::ViewMode::Grid;
        let toggle = div()
            .id("alcom-projects-view-toggle")
            .h(spacing.h_9)
            .px(spacing.sp_3)
            .flex()
            .items_center()
            .gap(spacing.sp_2)
            .rounded(theme.radii.md)
            .text_color(colors.accent_foreground)
            .hover(|style| style.bg(ghost_hover_bg(theme)))
            .on_click(cx.listener(|this, _event, _window, cx| this.toggle_view_mode(cx)))
            .child(
                div().w(px(16.0)).h(px(16.0)).child(
                    svg()
                        .data(&svg_bytes(
                            if grid {
                                Icon::LayoutGrid
                            } else {
                                Icon::LayoutList
                            },
                            colors.accent_foreground,
                        ))
                        .text_color(colors.accent_foreground)
                        .w_full()
                        .h_full(),
                ),
            )
            .child(
                div()
                    .ml(spacing.sp_2)
                    .text_size(theme.typography.sm)
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.tr(if grid {
                        "projects:grid view"
                    } else {
                        "projects:list view"
                    })),
            );

        // The search field: the resting-state div wrapped in the element
        // that registers the view's input handler during paint.
        // Slotted (projects/index.tsx:253 `HNavBarElementSlot`): the
        // slot's `compact:h-9` keeps the field 36px under compact.
        let search = search_field::search_field(
            theme,
            locales,
            language,
            &self.search_query,
            &search_fh,
            true,
        );
        let search = FocusedFieldElement::new(search_fh, cx.entity().clone(), search);

        // `leading`: `flex items-center gap-2 me-auto grow shrink h-full` —
        // the grow pushes the trailing group to the right edge.
        let leading = div()
            .flex()
            .items_center()
            .gap(spacing.sp_2)
            .flex_1()
            .child(title)
            .child(refresh)
            .child(search)
            .child(toggle);

        // `trailing`: the create buttons — the old `flex divide-x` group:
        // the create button opens the create-project dialog; the chevron
        // toggles its dropdown menu, whose single "Add Existing Project"
        // item runs the picker flow (the old `DropdownMenu`, ticket #031).
        // The open menu anchors below the pair from the relative wrapper
        // (the kit select's wrapper pattern).
        let create = Button::new(
            "alcom-projects-create",
            self.tr("projects:create new project"),
        )
        .px(spacing.sp_4, spacing.sp_3)
        .rounded_right_none()
        .variant(ButtonVariant::Default)
        // `HNavBarButton` (index.tsx:296-302): `compact:h-9`.
        .navbar()
        .on_click(cx.listener(|this, _event, _window, cx| {
            // The old radix menu dismisses on the outside interaction
            // before the button's click lands.
            this.create_menu_open = false;
            this.start_create_project(cx);
        }))
        .build(theme);
        let trigger_fh = self
            .create_trigger_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.create_menu_handles
            .resize_with(1, || cx.focus_handle());
        let menu_name = SharedString::from("alcom-projects-create-more");
        let weak = cx.entity().downgrade();
        let menu_items = Rc::new(vec![
            MenuItem::new(self.tr("projects:add existing project"))
                .on_select(on_view_action(&weak, |view, cx| {
                    view.add_existing_project(cx)
                })),
        ]);
        let on_open_change: Option<Rc<BoolAction>> =
            Some(Rc::new(on_view_open_change(&weak, |open, view, cx| {
                view.set_create_menu_open(open, cx)
            })));
        // The chevron click snapshot-toggles from the frame's open state:
        // the old radix menu dismisses on the outside pointer-down before
        // the click lands, so a click while open must close (the dismiss
        // already did) instead of reopening.
        let chevron_open = self.create_menu_open;
        let chevron = Button::icon_only("alcom-projects-create-more")
            .size(ButtonSize::Default)
            .icon(ButtonIcon::new(
                svg_bytes(Icon::ChevronDown, colors.primary_foreground),
                px(16.0),
                colors.primary_foreground,
            ))
            // The old trigger's `pl-2 pr-2` (index.tsx:305): 8px padding.
            .px(spacing.sp_2, spacing.sp_2)
            .rounded_left_none()
            .variant(ButtonVariant::Default)
            // The old slot wrapper's `compact:h-9` (index.tsx:303-308
            // `HNavBarElementSlot`): keeps 36px under compact.
            .navbar()
            .focus_handle(&trigger_fh)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.set_create_menu_open(!chevron_open, cx);
            }))
            .build(theme)
            // The old trigger measures 40x36 at parity (index.tsx:301-308
            // split-button chevron).
            .w(px(40.0))
            // The radix menu trigger's keys: ArrowDown opens the closed
            // menu; while open, the first/last keys jump into it and
            // Escape closes (the kit's shared trigger interpretation).
            .on_key_down(trigger_keydown(
                chevron_open,
                nav_disabled_mask(&menu_items, &self.create_menu_handles),
                self.create_menu_handles.clone(),
                on_open_change.clone(),
            ));
        let (on_pick, on_escape) = menu_callbacks(
            Rc::clone(&menu_items),
            &on_open_change,
            Some(trigger_fh.clone()),
        );
        // The old `flex divide-x` group (the kit's [`split_pair`] chrome,
        // index.tsx:293): the border lives on the chevron's slot wrapper,
        // so the pair's border-box geometry (and the icon's offset
        // inside it) matches the old `divide-x`.
        let mut create_cluster = div()
            .id(ElementId::Name("alcom-projects-create-cluster".into()))
            .relative()
            .child(split_pair(theme, create, chevron));
        if self.create_menu_open {
            create_cluster = create_cluster.child(anchored_menu_below(
                menu_panel(
                    &menu_name,
                    &menu_items,
                    &self.create_menu_handles,
                    on_pick,
                    on_escape,
                    theme,
                ),
                spacing.menu_side_offset,
            ));
        }
        let trailing = div()
            .flex()
            .items_center()
            .gap(spacing.sp_2)
            .flex_wrap()
            .justify_end()
            .child(create_cluster);

        // The navbar inner: `mx-auto flex flex-wrap items-center
        // justify-between text-primary gap-2 w-full`.
        let inner = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .text_color(colors.primary)
            .gap(spacing.sp_2)
            .w_full()
            .child(leading)
            .child(trailing);

        // The navbar card: the old `HNavBar` Card (`rounded-xl border
        // bg-card text-card-foreground shadow-xs`) with `shrink-0 px-2
        // py-2 w-full compact:p-1` (layout.tsx:44-46).
        let card = div()
            .w_full()
            .flex_shrink_0()
            .rounded(theme.radii.lg)
            .border(spacing.h_px)
            .border_color(colors.border)
            .bg(colors.card)
            .text_color(colors.card_foreground)
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )]);
        let card = if theme.compact {
            card.p(spacing.sp_1)
        } else {
            card.px(spacing.sp_2).py(spacing.sp_2)
        };
        card.child(inner)
    }

    /// The loading card: the shared suspense fallback
    /// ([`crate::widgets::loading_card`]).
    fn loading_card(&self, theme: &Theme) -> Div {
        crate::widgets::loading_card(theme, &self.tr("general:loading..."))
    }

    /// The failed-load card: the old `tc("projects:error:load error",
    /// {msg})` localized template as 16px text inside the shadow-none
    /// card — no centering.
    fn error_card(&self, theme: &Theme, message: &str) -> Div {
        let spacing = &theme.spacing;
        let colors = &theme.colors;
        let message = self
            .env
            .locales
            .t(
                self.language,
                "projects:error:load error",
                &Values::new().var("msg", message),
            )
            .into_owned();
        div()
            .w_full()
            .p(spacing.sp_4)
            .rounded(theme.radii.lg)
            .border(spacing.h_px)
            .border_color(colors.border)
            .bg(colors.card)
            .text_color(colors.card_foreground)
            .overflow_hidden()
            .child(div().text_size(theme.typography.base).child(message))
    }

    /// The native window uses a scrollable overlay with a fixed action row.
    /// Classic captures retain the original dialog and focus treatment.
    fn render_update_dialog(
        &mut self,
        theme: &Theme,
        locales: &Arc<LocaleSet>,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.library.classic {
            return self.update_overlay(window, cx);
        }
        let flow = self.update_dialog.as_ref()?;
        let weak = cx.entity().downgrade();
        let on_close: Rc<WindowAction> = Rc::new(on_view_action(&weak, |view, cx| {
            view.update_dialog = None;
            cx.notify();
        }));
        // The old `startDownload` (CheckForUpdateMessage.tsx:48): the
        // press folds the flow into `downloading` and runs the install
        // through alcom-core.
        let on_download: Rc<WindowAction> = Rc::new(on_view_action(&weak, |view, cx| {
            view.start_update_install(cx)
        }));
        let on_open_url: Rc<dyn Fn(&str)> = Rc::new(|url: &str| {
            if let Err(err) = os::open_that(url) {
                log::error!("failed to open the update URL: {err}");
            }
        });
        let callbacks = UpdateDialogCallbacks {
            on_close,
            on_download,
            on_open_url,
        };
        // The old radix dialog auto-focuses its first focusable element
        // and the baseline shows the ring around Dismiss; the handle is
        // created here and focused by the pending-focus block in render.
        let dismiss_fh = self
            .update_dialog_dismiss_fh
            .get_or_insert_with(|| cx.focus_handle());
        Dialog::new("alcom-updater", update_dialog_title(locales, language))
            .open(true)
            .content(update_dialog_content(
                flow, locales, language, theme, &callbacks, dismiss_fh,
            ))
            .build(theme)
    }

    /// The setup wizard's drain (ticket #053): the shared drain skeleton —
    /// collect the wizard's queued effects, apply each one through the
    /// shared arm applier.
    fn drain_setup(&mut self, cx: &mut Context<Self>) {
        let effects: Vec<SettingsSurfaceEffect> = self
            .setup
            .as_mut()
            .map(|screen| screen.drain())
            .unwrap_or_default();
        self.apply_settings_surface_effects(effects, cx);
    }

    /// The settings screen's drain (ticket #053): the same shared skeleton
    /// — collect the screen's queued effects, apply each one through the
    /// shared arm applier.
    fn drain_settings(&mut self, cx: &mut Context<Self>) {
        let effects: Vec<SettingsSurfaceEffect> = self
            .settings
            .as_mut()
            .map(|screen| screen.drain())
            .unwrap_or_default();
        self.apply_settings_surface_effects(effects, cx);
    }

    /// The drain skeleton: applies a gui-config screen's collected
    /// effects one at a time through the shared arm applier.
    fn apply_settings_surface_effects(
        &mut self,
        effects: Vec<SettingsSurfaceEffect>,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            self.apply_settings_surface_effect(effect, cx);
        }
    }

    /// The shared arm applier (ticket #053): one queued gui-config screen
    /// effect — the setup wizard's and the settings screen's arm bodies,
    /// verbatim. The wizard and Settings share a form, so a pending
    /// picker or reload can complete on either screen.
    fn apply_settings_surface_effect(
        &mut self,
        effect: SettingsSurfaceEffect,
        cx: &mut Context<Self>,
    ) {
        match effect {
            SettingsSurfaceEffect::Toast { kind, key, values } => {
                let (title, runs) = self.tr_rich(key, &values);
                self.push_rich_toast(kind, title, Some(runs), cx);
            }
            SettingsSurfaceEffect::Thrown(err) => self.push_thrown_error(err, cx),
            SettingsSurfaceEffect::Reload => {
                if let Some(screen) = self.settings_form_mut() {
                    screen.load();
                }
            }
            SettingsSurfaceEffect::Language(code) => {
                if let Some(language) = Language::parse(&code) {
                    self.language = language;
                }
            }
            SettingsSurfaceEffect::Theme(mode) => {
                self.theme_state.set_mode(ThemeMode::parse(&mode));
            }
            SettingsSurfaceEffect::Compact(compact) => {
                self.theme_state.set_compact(compact);
            }
            SettingsSurfaceEffect::Licenses => {
                // Edge: the wizard never raises Licenses — the licenses
                // link is the settings page's child route (set directly by
                // its render); the arm keeps the shared enum exhaustive.
                if let Some(screen) = self.settings.as_mut() {
                    screen.licenses_open = true;
                }
            }
            SettingsSurfaceEffect::Close => {
                self.setup = None;
                self.close_transients();
            }
            SettingsSurfaceEffect::Pick(kind) => self.pick_path(kind, cx),
        }
    }
}

impl Render for ProjectsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The one-time OS-appearance observation — the old UI's
        // `prefers-color-scheme` tracking under the `.system` theme class.
        if self.appearance_sub.is_none() {
            let weak = cx.entity().downgrade();
            self.appearance_sub = Some(observe_appearance(window, move |appearance, app| {
                if let Some(view) = weak.upgrade() {
                    view.update(app, |view, cx| {
                        if view.theme_state.set_appearance(appearance) {
                            cx.notify();
                        }
                    });
                }
            }));
        }

        // The setup wizard (ticket #018) replaces the whole shell: drain
        // its effects, then render the exclusive root. The drain runs
        // before the theme/language locals like the settings drain, so a
        // language/theme switch takes effect in this frame.
        if self.setup.is_some() {
            self.drain_setup(cx);
            // SettingsSurfaceEffect::Close finished the wizard: fall
            // through to the shell render; otherwise the exclusive root
            // takes over.
            if self.setup.is_some() {
                return self.render_setup_root(window, cx);
            }
        }

        // Drain the settings screen's channels and apply its effects
        // (ticket #016): toasts, thrown errors, reloads, the language and
        // theme switches, the licenses link, and the native pickers. This
        // runs before the theme/language locals are read below so a switch
        // takes effect in this frame, exactly as the old UI's state update.
        self.drain_settings(cx);

        // Drain the log screen's channels (ticket #018): a failed level
        // write throws (the old mutation's `onError`). The logs screen
        // carries no effect enum of its own (ADR-0002 — its single
        // variant is structurally unlike the six-variant contract), so
        // its drain returns the thrown errors, and the shared
        // thrown-error classification is their single source.
        let log_errors: Vec<RustError> = self
            .logs
            .as_mut()
            .map(|screen| screen.drain())
            .unwrap_or_default();
        for err in log_errors {
            self.push_thrown_error(err, cx);
        }

        // Drain the packages screen's channels and apply its effects
        // (ticket #017): toasts, thrown errors, and the native pickers.
        let packages_effects: Vec<PackagesEffect> = self
            .packages
            .as_mut()
            .map(|screen| screen.drain())
            .unwrap_or_default();
        for effect in packages_effects {
            match effect {
                PackagesEffect::Toast { kind, key, values } => {
                    let (title, runs) = self.tr_rich(key, &values);
                    self.push_rich_toast(kind, title, Some(runs), cx);
                }
                PackagesEffect::Thrown(err) => self.push_thrown_error(err, cx),
                PackagesEffect::Pick(kind) => self.pick_packages(kind, cx),
            }
        }

        let theme = self.theme_state.theme();
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let locales = Arc::clone(&self.env.locales);
        let language = self.language;

        // Drain the manage screen's channels (the package-cache listener
        // and the operation tasks) and apply the effects it returns.
        let manage_effects = self
            .manage
            .as_mut()
            .map(|manage| manage.drain(&locales, language, cx))
            .unwrap_or_default();
        for effect in manage_effects {
            match effect {
                ManageEffect::Toast { kind, title } => self.push_toast(kind, title, cx),
                ManageEffect::Reload => {
                    if let Some(manage) = self.manage.as_mut() {
                        manage.load(cx);
                    }
                }
                ManageEffect::OpenDependencyDialog {
                    unity_path,
                    unity_version,
                    missing,
                } => {
                    // The migration context's entry into the dialog: the
                    // seeding keeps the migration origin (batch mode).
                    self.open_migration_dependency_dialog(unity_path, unity_version, missing);
                }
            }
        }

        self.process_incoming(cx);
        let (palette, sizes) = self.library_metrics(window);
        let native = self.native_library_open();
        self.load_library_details(cx);
        let classic = self.library.classic;

        // The manage screen swaps the header (the old route renders the
        // whole page); the projects page keeps its own navbar.
        let manager = !classic && self.manage.is_some();
        let navbar = if manager {
            div()
        } else if let Some(manage) = self.manage.as_mut() {
            let manage_path = manage.project_path.clone();
            let manage_project = match &self.state {
                ProjectListState::Loaded(projects) => projects
                    .projects()
                    .iter()
                    .find(|project| project.path() == manage_path.as_str()),
                _ => None,
            };
            let manage_status = self.unity_statuses.get(&manage_path);
            let loading = manage.is_loading();
            render::header(
                manage,
                theme,
                &locales,
                language,
                manage_project,
                manage_status,
                loading,
                cx,
            )
        } else if native {
            self.library_header(palette, sizes, window, cx)
        } else if classic {
            self.navbar(cx)
        } else {
            div()
        };

        // The packages and settings pages swap the navbar and the body
        // (the old route); the settings licenses child route carries no
        // navbar at all (the old `licenses/index.tsx` renders the scroll
        // container alone).
        let repositories = self.native_repositories_open();
        let users = self.native_users_open();
        let templates = self.native_templates_open();
        let resource = self.native_resource_open();
        let native_logs = !classic && self.logs.is_some();
        let preferences = !classic && self.settings.is_some();
        if resource {
            self.connect_packages(cx);
        }
        let navbar = if resource || preferences {
            div()
        } else if let Some(screen) = self.packages.as_mut() {
            crate::packages::render::navbar(window, screen, theme, &locales, language, cx)
        } else if self.settings.is_some() {
            if self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.licenses_open)
            {
                div().hidden()
            } else {
                crate::settings::render::navbar_card(theme, &locales, language)
            }
        } else {
            navbar
        };

        // The log screen swaps the navbar too (the old `/log` route).
        let navbar = if native_logs {
            div()
        } else if let Some(logs) = self.logs.as_mut() {
            crate::logs::render::navbar(logs, theme, &locales, language, cx)
        } else {
            navbar
        };

        // The grid's sort select needs one focus handle per option.
        self.select_handles
            .resize_with(grid::GRID_SORT_OPTIONS.len(), || cx.focus_handle());

        // The old rows treat `isFetching || inProgress` as loading.
        let loading = self.loading();

        // The just-opened dialog's autofocus (the old `autoFocus`): focus
        // the field's handle on the first frame it exists.
        if self.pending_field_focus {
            self.pending_field_focus = false;
            if matches!(self.dialog, Some(ProjectDialog::Rename(_))) {
                let handle = self
                    .dialog_field_fh
                    .get_or_insert_with(|| cx.focus_handle());
                handle.focus(window, cx);
            }
        }

        // The update dialog's Dismiss autofocus (the old radix dialog
        // focuses its first focusable element on open and the baseline
        // shows its ring): focus the handle on the first frame the
        // dialog exists.
        if self.library.classic && self.pending_update_dialog_focus && self.update_dialog.is_some()
        {
            self.pending_update_dialog_focus = false;
            let handle = self
                .update_dialog_dismiss_fh
                .get_or_insert_with(|| cx.focus_handle());
            handle.focus(window, cx);
        }

        // The main area: the manage screen's body when open (the old
        // route renders the whole page), else the loading/error card or
        // the list itself.
        let main: Div = if preferences {
            self.settings_body(palette, sizes, window, cx)
        } else if native_logs {
            self.logs_body(palette, sizes, window, cx)
        } else if let Some(logs) = self.logs.as_mut() {
            crate::logs::render::card(window, logs, theme, &locales, language, cx)
        } else if templates {
            self.templates_body(palette, sizes, window, cx)
        } else if users {
            self.local_body(palette, sizes, window, cx)
        } else if repositories {
            self.repository_body(palette, sizes, window, cx)
        } else if let Some(screen) = self.packages.as_mut() {
            crate::packages::render::body(window, screen, theme, &locales, language, cx)
        } else if let Some(settings) = self.settings.as_mut() {
            if settings.licenses_open {
                let on_open_url = Rc::new(|url: &str| {
                    if let Err(err) = os::open_that(url) {
                        log::error!("failed to open {url}: {err}");
                    }
                });
                crate::settings::licenses::page(theme, on_open_url)
            } else {
                crate::settings::render::body(window, settings, theme, &locales, language, cx)
            }
        } else if manager {
            self.manager_body(palette, sizes, window, cx)
        } else if let Some(manage) = self.manage.as_mut() {
            let loading = manage.is_loading();
            render::body(manage, theme, &locales, language, loading, cx)
        } else {
            match &self.state {
                ProjectListState::NotLoaded | ProjectListState::Loading => self.loading_card(theme),
                ProjectListState::Failed(message) => self.error_card(theme, message),
                ProjectListState::Loaded(_) if native => self.library_body(palette, sizes, cx),
                ProjectListState::Loaded(_) => {
                    let projects = self.visible_projects();
                    if self.view_mode == listing::ViewMode::Grid {
                        grid::grid(
                            window,
                            theme,
                            &locales,
                            language,
                            &projects,
                            self.sorting,
                            self.now_ms,
                            loading,
                            &self.unity_statuses,
                            &self.open_unity_guard,
                            &self.select_handles,
                            self.grid_sort_menu_open,
                            cx,
                        )
                    } else {
                        table::table(
                            window,
                            theme,
                            &locales,
                            language,
                            &projects,
                            self.sorting,
                            self.now_ms,
                            loading,
                            &self.unity_statuses,
                            &self.open_unity_guard,
                            cx,
                        )
                    }
                }
            }
        };

        // The mismatch dialog (the old `-project-list-mismatch`). The old
        // dialog registers no `onOpenChange` — Escape is a no-op by design.
        let dialog = (classic && self.mismatch_open == Some(true))
            .then(|| match &self.state {
                ProjectListState::Loaded(projects) => Dialog::new(
                    "alcom-projects-mismatch",
                    self.tr("projects:dialog:mismatch-found"),
                )
                .open(true)
                .content(mismatch::content(
                    window,
                    theme,
                    &locales,
                    language,
                    projects,
                    &self.keep_projects,
                    cx,
                ))
                .build(theme),
                _ => None,
            })
            .flatten();

        // The row context menu (the old row/grid ellipsis menus).
        let menu_project = self
            .open_menu
            .as_ref()
            .and_then(|(path, _)| match &self.state {
                ProjectListState::Loaded(projects) => projects
                    .projects()
                    .iter()
                    .find(|project| project.path() == path.as_str()),
                _ => None,
            });
        let weak = cx.entity().downgrade();
        let mut menu_items: Vec<MenuItem> = menu_project
            .map(|project| {
                row_actions::menu_items(
                    &locales,
                    language,
                    project,
                    !native && self.view_mode == listing::ViewMode::Grid,
                    native,
                    loading,
                    &weak,
                )
            })
            .unwrap_or_default();
        if native && let Some(project) = menu_project {
            self.add_library_actions(&mut menu_items, project, &weak);
        }
        let options = self.library_menu(cx);
        self.menu_handles
            .resize_with(menu_items.len(), || cx.focus_handle());
        if native
            && self.open_menu.is_some()
            && !self.menu_handles.iter().any(|h| h.is_focused(window))
            && let Some(focus) = self
                .menu_handles
                .iter()
                .zip(nav_disabled_mask(&menu_items, &self.menu_handles))
                .find_map(|(handle, disabled)| (!disabled).then_some(handle))
        {
            focus.focus(window, cx);
        }
        let menu = ContextMenu::new("alcom-projects-row-menu", menu_items, &self.menu_handles);
        let menu = if native {
            menu.menu_width(px(244.))
        } else {
            menu
        };
        let menu = menu
            .open_at(self.open_menu.as_ref().and_then(|(_, position)| *position))
            .on_open_change(on_view_open_change(&weak, |open, view, cx| {
                if !open {
                    view.open_menu = None;
                    cx.notify();
                }
            }))
            .build(theme);

        // The launch-options dialog resizes its per-row focus handles to
        // the displayed list before the build reads them (the settings
        // screen's dialog-field handles work the same way).
        if let Some(ProjectDialog::LaunchOptions(state)) = &self.dialog {
            let len = if classic || state.dialog.customize {
                state.dialog.displayed().len()
            } else {
                0
            };
            self.launch_options_fhs
                .resize_with(len, || cx.focus_handle());
        }

        // The ticket #013 interaction dialogs (remove / display name /
        // copy / Unity flows); the old dialogs register no close handler.
        let native_creation = !classic && matches!(self.dialog, Some(ProjectDialog::Create(_)));
        let interaction_dialog = match &mut self.dialog {
            Some(_) if !classic => None,
            Some(dialog) => dialogs::build(
                window,
                theme,
                &locales,
                language,
                dialog,
                self.dialog_field_fh.as_ref(),
                &self.launch_options_fhs,
                cx,
            ),
            None => None,
        };

        // The toast stack (the old react-toastify container): the kit
        // positions it bottom-right against the relative root.
        self.toast_handles
            .resize_with(self.toasts.len(), || cx.focus_handle());
        let weak_toasts = cx.entity().downgrade();
        let toast_stack = ToastStack::new(&self.toasts)
            .on_close(move |index, _window, app| {
                if let Some(view) = weak_toasts.upgrade() {
                    view.update(app, |view, cx| {
                        if index < view.toasts.len() {
                            view.toasts.remove(index);
                            cx.notify();
                        }
                    });
                }
            })
            .close_handles(&self.toast_handles)
            .build(theme);

        // The manage screen's anchored menus and dialogs (ticket #014).
        let (manage_menus, manage_dialogs): (Vec<Stateful<Div>>, Vec<Stateful<Div>>) =
            if let Some(manage) = self.manage.as_mut() {
                (
                    render::menus(classic, manage, theme, &locales, language, cx),
                    render::dialogs(classic, manage, theme, &locales, language, cx),
                )
            } else {
                (Vec::new(), Vec::new())
            };

        if manager
            && let Some(m) = &self.manage
            && m.project_menu_below.is_some()
            && !m.project_handles.iter().any(|h| h.is_focused(window))
            && let Some(focus) = m.project_handles.first()
        {
            focus.focus(window, cx);
        }
        let prompt = if !classic && !native_creation
            || matches!(self.dialog, Some(ProjectDialog::LegacyMigration(_)))
        {
            self.project_prompt(palette, sizes, window, cx)
        } else {
            None
        };
        let package_review = if manager {
            self.package_review(palette, sizes, window, cx)
        } else {
            None
        };

        // The settings screen's editor dialogs (ticket #016).
        let settings_dialogs: Vec<Stateful<Div>> = if preferences {
            self.settings_overlay(palette, sizes, window, cx)
                .into_iter()
                .collect()
        } else {
            self.settings
                .as_mut()
                .map(|settings| {
                    crate::settings::render::dialogs(
                        window, settings, theme, &locales, language, cx,
                    )
                    .into_iter()
                    .collect()
                })
                .unwrap_or_default()
        };

        // The packages screen's dialogs and anchored menus (ticket #017).
        let (packages_dialog, packages_menus): (Option<Stateful<Div>>, Vec<Stateful<Div>>) =
            if templates || native_creation {
                (
                    self.template_dialog(palette, sizes, window, cx),
                    self.template_menu(palette, window, cx)
                        .into_iter()
                        .collect(),
                )
            } else if users {
                (
                    self.local_dialog(palette, sizes, window, cx),
                    self.local_menu(palette, window, cx).into_iter().collect(),
                )
            } else if repositories {
                (
                    self.source_dialog(palette, sizes, window, cx),
                    self.repository_menu(palette, window, cx)
                        .into_iter()
                        .collect(),
                )
            } else if let Some(screen) = self.packages.as_mut() {
                (
                    crate::packages::render::dialogs(window, screen, theme, &locales, language, cx),
                    crate::packages::render::menus(screen, theme, &locales, language, cx),
                )
            } else {
                (None, Vec::new())
            };
        let weak_shell = cx.entity().downgrade();
        let drawer = self.library_drawer(palette, sizes, cx);
        let sidebar = if classic {
            shell::sidebar(
                theme,
                &locales,
                language,
                &self.app_version,
                if self.logs.is_some() {
                    "logs"
                } else if self.settings.is_some() {
                    "settings"
                } else if self.packages.is_some() {
                    "resources"
                } else {
                    "projects"
                },
                // The projects entry: back-navigation to the projects
                // screen (the old `/` route, SideBar.tsx:99-102).
                Some(Rc::new(on_view_action(&weak_shell, |view, cx| {
                    view.open_projects(cx)
                }))),
                Some(Rc::new(on_view_action(&weak_shell, |view, cx| {
                    view.open_settings(cx)
                }))),
                Some(Rc::new(on_view_action(&weak_shell, |view, cx| {
                    view.open_packages(cx)
                }))),
                Some(Rc::new(on_view_action(&weak_shell, |view, cx| {
                    view.open_logs(cx)
                }))),
                // The update chip: its data is the old query's
                // `availableUpdate.data` and its click the old
                // `checkForUpdateAndShowResult`.
                self.available_update.as_deref(),
                Some(Rc::new(on_view_action(&weak_shell, |view, cx| {
                    view.check_for_update(cx)
                }))),
            )
            .into_any_element()
        } else if sizes.mobile {
            self.mobile_header(palette, sizes, cx).into_any_element()
        } else {
            self.library_sidebar(palette, sizes, cx).into_any_element()
        };

        div()
            .on_drop(cx.listener(Self::drop_import_files))
            .size_full()
            .relative()
            .flex()
            .flex_row()
            // The old body background: `linear-gradient(to bottom,
            // var(--background-start), var(--background-end))`.
            .bg(linear_gradient(
                180.0,
                linear_color_stop(Hsla::from(colors.background_start), 0.0),
                linear_color_stop(Hsla::from(colors.background_end), 1.0),
            ))
            .text_color(colors.foreground)
            // The dev language switcher (old UI: Ctrl+L / Cmd+L, Shift
            // reverses) — bound in `app::run`.
            .on_action(cx.listener(|this, _: &RefreshProjects, _window, cx| {
                if !this.library.classic
                    && let Some(manage) = this.manage.as_mut()
                {
                    manage.refresh_catalog(cx);
                } else if !this.library.classic
                    && let Some(screen) = this.settings.as_mut()
                {
                    if screen.dialog.is_none() {
                        screen.load();
                    }
                } else if this.template_modal_open() {
                    // A preview and its submit action use one versioned snapshot.
                } else if this.native_templates_open() {
                    let screen = this.packages.as_mut().unwrap();
                    if !screen.template_busy() {
                        screen.load_creation();
                        this.library.templates.menu = None;
                        cx.notify();
                    }
                } else if this.native_users_open() {
                    let screen = this.packages.as_mut().unwrap();
                    if !screen.local_busy() && !screen.local_dialog_open() {
                        screen.load_user_packages();
                        cx.notify();
                    }
                } else if this.native_repositories_open() {
                    this.packages.as_mut().unwrap().refresh_sources();
                    cx.notify();
                } else {
                    this.refresh(cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &CycleLanguageNext, _window, cx| this.cycle_language(1, cx)),
            )
            .on_action(cx.listener(|this, _: &CycleLanguagePrevious, _window, cx| {
                this.cycle_language(-1, cx)
            }))
            .on_action(
                cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)),
            )
            .when(!classic, |root| {
                root.bg(palette.base)
                    .text_color(palette.text)
                    .text_size(px(if sizes.compact { 13. } else { 14. }))
            })
            .when(!classic && sizes.mobile, |d| d.flex_col())
            .child(sidebar)
            .child(
                // The old wrapper: `h-screen grow overflow-hidden flex p-3
                // compact:p-2` (route.tsx:84).
                div()
                    .flex_1()
                    .overflow_hidden()
                    .flex()
                    .min_w_0()
                    .p(
                        if native || manager || resource || native_logs || preferences {
                            px(sizes.pad)
                        } else if theme.compact {
                            spacing.sp_2
                        } else {
                            spacing.sp_3
                        },
                    )
                    .when(native || manager || resource || preferences, |d| {
                        d.pb(px(0.))
                    })
                    .when(manager, |d| d.pt(px(sizes.pad * 0.65)))
                    .child(
                        // `VStack`: `flex flex-col w-full gap-3 compact:gap-2`
                        // (layout.tsx:26).
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .min_w_0()
                            .gap(if manager || resource || native_logs || preferences {
                                px(0.)
                            } else if native {
                                px(if sizes.compact || sizes.pad <= 15. {
                                    17.
                                } else if sizes.pad <= 24. {
                                    19.
                                } else {
                                    23.
                                })
                            } else if theme.compact {
                                spacing.sp_2
                            } else {
                                spacing.sp_3
                            })
                            .child(navbar)
                            .child(
                                // `main`: `shrink overflow-hidden flex w-full h-full`.
                                div()
                                    .flex()
                                    .flex_row()
                                    .overflow_hidden()
                                    .w_full()
                                    .flex_1()
                                    .child(main),
                            ),
                    ),
            )
            .children(drawer)
            .children(dialog)
            .children(interaction_dialog)
            .child(menu)
            .children(options)
            .children(manage_menus)
            .children(manage_dialogs)
            .children(package_review)
            .children(settings_dialogs)
            .children(packages_dialog)
            .children(packages_menus)
            .children(prompt)
            .children(self.editor_install_dialog(palette, sizes, window, cx))
            .children(self.render_update_dialog(theme, &locales, language, window, cx))
            .child(toast_stack)
    }
}

/// The view's inline text input: keystrokes route to the focused field —
/// the search field, or the open dialog's text field (ticket #013). The
/// wrapper element in [`crate::projects::search_field`] registers the
/// handler during paint. The fields are single lines without IME marking,
/// so the selection/marking queries stay minimal.
impl EntityInputHandler for ProjectsView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let query = self.focused_field_text(window);
        let start = utf16_offset_to_byte(query.as_str(), range_utf16.start)?;
        let end = utf16_offset_to_byte(query.as_str(), range_utf16.end)?;
        actual_range.replace(range_utf16);
        Some(query[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.workspace_search_range(window)
            .map(|range| UTF16Selection {
                range,
                reversed: false,
            })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn text_length_utf16(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.focused_field_text(window).encode_utf16().count())
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .or_else(|| self.workspace_search_range(window))
            .unwrap_or(0..0);
        let current = self.focused_field_text(window);
        let (Some(start), Some(end)) = (
            utf16_offset_to_byte(&current, range.start),
            utf16_offset_to_byte(&current, range.end),
        ) else {
            return;
        };
        let mut next = String::with_capacity(current.len() + text.len());
        next.push_str(&current[..start]);
        next.push_str(text);
        next.push_str(&current[end..]);
        match self.input_target(window) {
            InputTarget::Search => self.set_search_query(&next, cx),
            InputTarget::ManageSearch => self.set_manage_search(&next, cx),
            InputTarget::SettingsSearch => self.set_settings_search(&next, cx),
            InputTarget::LogSearch => self.set_log_search(&next, cx),
            InputTarget::RenameName => self.set_rename_name(&next, cx),
            InputTarget::CopyName => self.set_copy_name(&next, cx),
            InputTarget::TemplateField => self.write_template_input(next, cx),
            InputTarget::CreateName => self.set_create_name(&next, cx),
            InputTarget::LaunchOptionArg(index) => self.set_launch_option_arg(index, &next, cx),
            InputTarget::SettingsLaunchArg(index) => self.set_settings_launch_arg(index, &next, cx),
            InputTarget::SettingsEnvName(index) => self.set_settings_env_name(index, &next, cx),
            InputTarget::SettingsEnvValue(index) => self.set_settings_env_value(index, &next, cx),
            InputTarget::PackagesImportText => {
                if let Some(screen) = self.packages.as_mut() {
                    self.library.query_selected = false;
                    screen.sources.list = next;
                    screen.sources.origin = None;
                    screen.sources.error = None;
                    cx.notify();
                }
            }
            InputTarget::PackagesSearch => self.set_packages_search(&next, cx),
            InputTarget::PackagesAddUrl => self.set_packages_add_url(&next, cx),
            InputTarget::PackagesAddHeaderName(index) => {
                self.set_packages_add_header_name(index, &next, cx)
            }
            InputTarget::PackagesAddHeaderValue(index) => {
                self.set_packages_add_header_value(index, &next, cx)
            }
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // No IME marking in a plain search field — splice like a plain
        // replace.
        self.replace_text_in_range(range_utf16, new_text, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// The keystroke target's read side: the focused field's current text
/// through the owning screen's optional state. A `None` screen or a
/// variant miss falls back to the empty string, keeping the input
/// handler's backing string total. Read-only by design — the write side
/// stays in the dispatch match: the set side carries per-variant side
/// effects (the anchor reset, the auto-scroll flag, the debounced name
/// checks), and the two argument dialogs read the displayed list but
/// write the raw argument vector.
fn focused_text<T>(screen: Option<&T>, read: impl FnOnce(&T) -> Option<String>) -> String {
    screen.and_then(read).unwrap_or_default()
}

/// The byte offset of the UTF-16 code-unit offset `offset` in `text`; an
/// offset overshooting the string is `None` (the caller treats the range as
/// invalid).
fn utf16_offset_to_byte(text: &str, offset: usize) -> Option<usize> {
    let mut utf16_count = 0;
    for (idx, ch) in text.char_indices() {
        if utf16_count >= offset {
            return Some(idx);
        }
        utf16_count += ch.len_utf16();
    }
    (utf16_count == offset).then_some(text.len())
}

/// Percent-encodes `value` the way the old `URLSearchParams.append` does
/// (application/x-www-form-urlencoded: alphanumerics and `*-._` pass, a
/// space becomes `+`, everything else becomes `%XX`).
fn form_urlencoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The create flow's pick-stage result — the old command's three picker
/// outcomes; a picker failure and the empty single-selection both return
/// before the settings chain (see `ProjectsView::create_pick_location`).
enum CreatePick {
    Cancelled,
    Invalid,
    Selected(String),
}

/// The add flow's pick-stage result — the old command's result enum: a
/// cancelled pick, an invalid selection, a logged picker failure, or the
/// picked paths (see `ProjectsView::add_existing_project`).
enum AddPick {
    Cancelled,
    Invalid,
    Failed,
    Paths(Vec<String>),
}

/// The five picker flows' failure-surface tests (ticket #042) — a
/// dedicated module so the shared in-file test mod stays untouched.
#[cfg(test)]
mod picker_flow_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::LocaleSet;
    use crate::manage::migration_flow::{MigrationFlow, MigrationPhase};
    pub(super) use crate::test_support::test_env;
    use crate::theme::ThemeMode;
    use crate::widgets::test_support::redraw_window;
    use alcom_core::config::UnityHubAccessMethod;
    use alcom_core::operations::projects::{
        ProjectListListener, TauriProjects, TauriUpdatedRealProjectInfo, add_projects_from_paths,
    };
    use alcom_core::state::{GuiConfigState, PackagesState, SettingsState};
    use gpui::{TestAppContext, VisualTestContext};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use vrc_get_vpm::io::DefaultEnvironmentIo;

    /// The old UI harness's frozen clock: 2026-06-15T12:00:00Z in millis.
    const NOW_MS: i64 = 1_781_524_800_000;

    /// The core-listener stand-in for the tests: the event stream isn't
    /// asserted on, so both methods only note the event.
    struct LoggingProjectListListener;

    impl ProjectListListener for LoggingProjectListListener {
        fn update_in_progress(&self, in_progress: bool) {
            log::info!("project list sync in progress: {in_progress}");
        }
        fn project_updated(&self, _project: TauriUpdatedRealProjectInfo) {
            log::info!("project updated");
        }
    }

    /// Creates a minimal Unity project loadable by the core, mirroring
    /// alcom-core's own test fixture.
    pub(super) fn create_test_project(root: &Path, name: &str) -> PathBuf {
        let path = root.join(name);
        std::fs::create_dir_all(path.join("Packages")).unwrap();
        std::fs::write(
            path.join("Packages/vpm-manifest.json"),
            r#"{"dependencies":{},"locked":{}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(path.join("ProjectSettings")).unwrap();
        std::fs::write(
            path.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.6f1\n\
             m_EditorVersionWithRevision: 2022.3.6f1 (b9e6e7e9fa2d)\n",
        )
        .unwrap();
        path
    }

    /// Drives the gpui test scheduler until `done` holds, or fails.
    pub(super) fn drive_until(
        cx: &mut TestAppContext,
        what: &str,
        done: impl Fn(&mut TestAppContext) -> bool,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{what} never happened"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Pumps the executor and probes `$op`'s time-bounded read of the
    /// project's saved value until it returns `expected`, then returns
    /// the read; returns the last read when the attempts run out. `None`
    /// means the read timed out because a view-spawned write still holds
    /// the vcc-db named mutex (`VccDatabaseConnection::connect` locks it
    /// per database path for the connection's whole life, and that task
    /// only advances on executor pumps) — callers pump the executor
    /// between attempts. The read rides a scoped thread: the main thread
    /// holds the suspended task's tokio runtime-context guard.
    macro_rules! settle_read_back {
        ($cx:expr, $runtime:expr, $io:expr, $path:expr, $expected:expr, $op:path) => {{
            // Bind once: the `move` closure captures this `Copy`
            // reference rather than moving the owner each attempt.
            let rt = $runtime;
            let mut last = None;
            for _ in 0..40 {
                $cx.run_until_parked();
                std::thread::sleep(std::time::Duration::from_millis(5));
                let io = $io.clone();
                let path = $path.to_string();
                last = std::thread::scope(|scope| {
                    scope
                        .spawn(move || {
                            let _entered = rt.enter();
                            rt.block_on(tokio::time::timeout(
                                std::time::Duration::from_millis(300),
                                $op(&io, path),
                            ))
                            .ok()
                            .map(|result| result.unwrap())
                        })
                        .join()
                        .unwrap()
                });
                if last == *$expected {
                    break;
                }
            }
            last
        }};
    }

    /// The sentinel-gated fake Unity Hub: blocks until `sentinel` exists,
    /// then prints `installed` — the headless hub's `installed at` line
    /// format. The tests point the settings at it to drive hub updates.
    #[cfg(unix)]
    pub(super) fn fake_unity_hub(
        hub_dir: &std::path::Path,
        name: &str,
        sentinel: &std::path::Path,
        installed: &str,
    ) -> std::path::PathBuf {
        let hub_path = hub_dir.join(name);
        std::fs::write(
            &hub_path,
            format!(
                "#!/bin/sh\nwhile [ ! -f {} ]; do sleep 0.02; done\necho '{}'\n",
                sentinel.display(),
                installed
            ),
        )
        .unwrap();
        std::fs::set_permissions(&hub_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        hub_path
    }

    /// The capture seed the parity harness installs (frozen clock, English
    /// version string, list view, default sorting).
    fn capture_seed() -> CaptureSeed {
        CaptureSeed {
            theme: ThemeMode::Light,
            view_mode: "List".to_string(),
            sorting: "lastModified".to_string(),
            now_ms: NOW_MS,
            app_version: "2.3.0".to_string(),
        }
    }

    /// Three projects with distinct last-modified times, one display name,
    /// and one favorite — the parity fixture's shape.
    pub(super) fn seeded_projects() -> TauriProjects {
        serde_json::from_value(serde_json::json!({
            "projects": [
                {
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
                    "is_valid": true
                },
                {
                    "name": "MyWorld",
                    "path": "/home/tester/Projects/MyWorld",
                    "project_type": "Worlds",
                    "unity": "2022.3.62f1",
                    "unity_revision": null,
                    "last_modified": 1_781_308_800_000i64,
                    "created_at": 1_749_043_200_000i64,
                    "display_name": "My Cool World",
                    "favorite": true,
                    "is_exists": true,
                    "is_valid": true
                },
                {
                    "name": "SDK2World",
                    "path": "/home/tester/Projects/SDK2World",
                    "project_type": "LegacySdk2",
                    "unity": "2019.4.31f1",
                    "unity_revision": null,
                    "last_modified": 1_743_465_600_000i64,
                    "created_at": 1_749_043_200_000i64,
                    "display_name": null,
                    "favorite": false,
                    "is_exists": true,
                    "is_valid": true
                }
            ],
            "only_in_vcc": [],
            "only_in_vrc_get": []
        }))
        .unwrap()
    }

    /// The mismatch fixture: two projects only in VCC, one only in ALCOM.
    fn mismatch_projects() -> TauriProjects {
        serde_json::from_value(serde_json::json!({
            "projects": [],
            "only_in_vcc": [
                { "path": "/home/tester/Projects/VccOnlyWorld" },
                { "path": "/home/tester/Projects/VccOnlyAvatar" }
            ],
            "only_in_vrc_get": [
                { "path": "/home/tester/Projects/GetOnlyWorld" }
            ]
        }))
        .unwrap()
    }

    /// The view-mode toggle flips List ↔ Grid immediately and persists the
    /// new mode through the GUI config — the old UI's `setViewMode` mutation
    /// (`environmentSetProjectViewMode`).
    #[gpui::test]
    async fn view_mode_toggle_updates_and_persists(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        assert_eq!(view.read_with(cx, |view, _| view.view_mode()), "List");

        view.update(cx, |view, cx| view.toggle_view_mode(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.view_mode()),
            "Grid",
            "the toggle must flip the view mode immediately"
        );
        drive_until(cx, "the view mode was persisted", |_| {
            env.config.get().project_view_mode == "Grid"
        });
        let file = std::fs::read_to_string(dir.path().join("vrc-get/gui-config.json")).unwrap();
        assert!(file.contains("\"Grid\""), "persisted config: {file}");

        view.update(cx, |view, cx| view.toggle_view_mode(cx));
        assert_eq!(view.read_with(cx, |view, _| view.view_mode()), "List");
        drive_until(cx, "the view mode was persisted back", |_| {
            env.config.get().project_view_mode == "List"
        });
    }

    /// A header click on a sorting column selects it (or reverses it when it
    /// is already the active key) and persists — the old UI's `setSorting`.
    #[gpui::test]
    async fn sorting_header_click_toggles_and_persists(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        assert_eq!(view.read_with(cx, |view, _| view.sorting()), "lastModified");

        view.update(cx, |view, cx| {
            view.set_sorting_key(listing::SortingKey::Name, cx);
        });
        assert_eq!(view.read_with(cx, |view, _| view.sorting()), "name");
        view.update(cx, |view, cx| {
            view.set_sorting_key(listing::SortingKey::Name, cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.sorting()),
            "nameReversed",
            "clicking the active key reverses it"
        );
        drive_until(cx, "the sorting was persisted", |_| {
            env.config.get().project_sorting == "nameReversed"
        });
        let file = std::fs::read_to_string(dir.path().join("vrc-get/gui-config.json")).unwrap();
        assert!(
            file.contains("\"nameReversed\""),
            "persisted config: {file}"
        );
    }

    /// The grid's sort select keeps the current direction when the key
    /// changes, and its arrow button flips the direction —
    /// `-projects-grid-card.tsx`.
    #[gpui::test]
    async fn grid_sorting_select_and_order(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));

        view.update(cx, |view, cx| {
            view.set_sorting_key(listing::SortingKey::Name, cx);
        });
        view.update(cx, |view, cx| {
            view.set_sorting_key(listing::SortingKey::Name, cx);
        });
        assert_eq!(view.read_with(cx, |view, _| view.sorting()), "nameReversed");

        view.update(cx, |view, cx| {
            view.set_grid_sorting_key(listing::SortingKey::Unity, cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.sorting()),
            "unityReversed",
            "a select change keeps the reversed direction"
        );

        view.update(cx, |view, cx| view.toggle_grid_order(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.sorting()),
            "unity",
            "the arrow button flips the direction"
        );
    }

    #[gpui::test]
    async fn overlapping_favorite_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let real = create_test_project(dir.path(), "Real");
        let other = create_test_project(dir.path(), "Other");
        runtime.block_on(async {
            add_projects_from_paths(
                &env.settings,
                &env.io,
                vec![
                    real.to_string_lossy().into_owned(),
                    other.to_string_lossy().into_owned(),
                ],
            )
            .await
            .unwrap();
        });

        let view = cx.new(|_| ProjectsView::new(env.clone()));
        let projects = runtime
            .block_on(get_projects(
                &env.settings,
                &env.io,
                Arc::new(LoggingProjectListListener),
            ))
            .unwrap();
        view.update(cx, |view, _| {
            view.seed_for_capture(projects, capture_seed())
        });

        let held = runtime
            .block_on(vrc_get_vpm::environment::VccDatabaseConnection::connect(
                &env.io,
            ))
            .unwrap();
        view.update(cx, |view, cx| {
            view.toggle_favorite(&real.to_string_lossy(), cx)
        });
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.toggle_favorite(&other.to_string_lossy(), cx)
        });
        cx.run_until_parked();
        view.update(cx, |view, cx| view.refresh(cx));
        drop(held);
        drive_until(cx, "reload after both favorites", |cx| {
            view.read_with(cx, |view, _| !view.refreshing)
        });
        assert!(view.read_with(cx, |view, _| favorite_of(view, &real.to_string_lossy())));
        assert!(view.read_with(cx, |view, _| favorite_of(view, &other.to_string_lossy())));
    }

    /// The favorite star flips optimistically; the core call persists it,
    /// and a failed call reverts the flip — `FavoriteStarButton.tsx`.
    #[gpui::test]
    async fn favorite_toggle_is_optimistic_persists_and_reverts(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let real = create_test_project(dir.path(), "Real");
        runtime.block_on(async {
            add_projects_from_paths(
                &env.settings,
                &env.io,
                vec![real.to_string_lossy().into_owned()],
            )
            .await
            .unwrap();
        });

        let view = cx.new(|_| ProjectsView::new(env.clone()));
        let projects = serde_json::from_value(serde_json::json!({
            "projects": [
                {
                    "name": "Ghost",
                    "path": "/nonexistent/Ghost",
                    "project_type": "Worlds",
                    "unity": "2022.3.62f1",
                    "unity_revision": null,
                    "last_modified": 1_781_481_600_000i64,
                    "created_at": 1_749_043_200_000i64,
                    "display_name": null,
                    "favorite": false,
                    "is_exists": false,
                    "is_valid": false
                },
                {
                    "name": "Real",
                    "path": real.to_string_lossy(),
                    "project_type": "Worlds",
                    "unity": "2022.3.62f1",
                    "unity_revision": null,
                    "last_modified": 1_781_481_600_000i64,
                    "created_at": 1_749_043_200_000i64,
                    "display_name": null,
                    "favorite": false,
                    "is_exists": true,
                    "is_valid": true
                }
            ],
            "only_in_vcc": [],
            "only_in_vrc_get": []
        }))
        .unwrap();
        view.update(cx, |view, _| {
            view.seed_for_capture(projects, capture_seed())
        });

        // The failing path: the flip is instant, the revert lands with the
        // core's "project not found" error.
        view.update(cx, |view, cx| {
            view.toggle_favorite("/nonexistent/Ghost", cx)
        });
        assert!(
            view.read_with(cx, |view, _| { favorite_of(view, "/nonexistent/Ghost") }),
            "the favorite must flip optimistically"
        );
        drive_until(cx, "the failed favorite was reverted", |cx| {
            !view.read_with(cx, |view, _| favorite_of(view, "/nonexistent/Ghost"))
        });

        // The succeeding path: after the core call, a refresh reads the
        // persisted favorite back.
        view.update(cx, |view, cx| {
            view.toggle_favorite(&real.to_string_lossy(), cx)
        });
        assert!(view.read_with(cx, |view, _| favorite_of(view, &real.to_string_lossy())));
        view.update(cx, |view, cx| view.refresh(cx));
        drive_until(cx, "the favorite was persisted", |cx| {
            view.read_with(cx, |view, _| match &view.state {
                ProjectListState::Loaded(projects) => projects
                    .projects()
                    .iter()
                    .any(|p| p.name() == "Real" && p.favorite()),
                _ => false,
            })
        });
    }

    fn favorite_of(view: &ProjectsView, path: &str) -> bool {
        match &view.state {
            ProjectListState::Loaded(projects) => projects
                .projects()
                .iter()
                .find(|p| p.path() == path)
                .map(|p| p.favorite())
                .unwrap_or(false),
            _ => false,
        }
    }

    /// The search query filters the visible projects (name or display name)
    /// and the sorting orders them, favorites first — `sortSearchProjects`.
    #[gpui::test]
    async fn search_and_sorting_drive_the_visible_projects(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, _| {
            view.seed_for_capture(seeded_projects(), capture_seed())
        });

        // Default sorting (last modified descending) with the favorite
        // floating to the top.
        fn names(view: &ProjectsView) -> Vec<String> {
            view.visible_projects()
                .iter()
                .map(|p| p.name().to_string())
                .collect()
        }
        assert_eq!(
            view.read_with(cx, |view, _| names(view)),
            vec!["MyWorld", "AvatarWorld", "SDK2World"],
            "the favorite floats to the top, the rest sorts by last modified descending"
        );

        view.update(cx, |view, cx| view.set_search_query("cool", cx));
        assert_eq!(view.read_with(cx, |view, _| names(view)), vec!["MyWorld"]);

        view.update(cx, |view, cx| view.set_search_query("sdk", cx));
        assert_eq!(view.read_with(cx, |view, _| names(view)), vec!["SDK2World"]);

        view.update(cx, |view, cx| view.set_search_query("", cx));
        assert_eq!(view.read_with(cx, |view, _| names(view)).len(), 3);

        // Sorting by name: display names ascending, favorites still first.
        view.update(cx, |view, cx| {
            view.set_sorting_key(listing::SortingKey::Name, cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| names(view)),
            vec!["MyWorld", "AvatarWorld", "SDK2World"],
            "the favorite floats first; AvatarWorld sorts before SDK2World by display name"
        );
    }

    /// The mismatch dialog opens itself while undecided, initializes its
    /// keep set from the ALCOM-only projects, toggles on click, closes on
    /// "Check later", and applies through the core on "Apply changes".
    #[gpui::test]
    async fn mismatch_dialog_state_machine(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.seed_for_capture(mismatch_projects(), capture_seed())
        });

        assert_eq!(
            view.read_with(cx, |view, _| view.mismatch_open()),
            Some(true),
            "the dialog opens while undecided and a mismatch exists"
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.keep_projects()),
            vec!["/home/tester/Projects/GetOnlyWorld".to_string()],
            "the keep set starts from the ALCOM-only projects"
        );

        // Toggling a VCC-only project into the keep set, and back out.
        view.update(cx, |view, _| {
            view.toggle_mismatch_keep("/home/tester/Projects/VccOnlyWorld")
        });
        assert!(view.read_with(cx, |view, _| {
            view.keep_projects()
                .contains(&"/home/tester/Projects/VccOnlyWorld".to_string())
        }));
        view.update(cx, |view, _| {
            view.toggle_mismatch_keep("/home/tester/Projects/VccOnlyWorld")
        });
        assert!(!view.read_with(cx, |view, _| {
            view.keep_projects()
                .contains(&"/home/tester/Projects/VccOnlyWorld".to_string())
        }));

        // "Check later" closes the dialog but keeps it closed.
        view.update(cx, |view, cx| view.check_later_mismatch(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.mismatch_open()),
            Some(false)
        );

        // "Apply changes" runs the core fix; the old UI's mutation closes
        // the dialog in `onSettled` whatever the outcome (and invalidates
        // the list), so the dialog settles closed even when the core fails
        // on the throwaway IO.
        view.update(cx, |view, _| {
            view.seed_for_capture(mismatch_projects(), capture_seed())
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.mismatch_open()),
            Some(true),
            "a fresh load re-opens the dialog"
        );
        view.update(cx, |view, cx| view.apply_mismatch(cx));
        drive_until(cx, "the apply settled and closed the dialog", |cx| {
            view.read_with(cx, |view, _| view.mismatch_open().is_none())
        });
    }

    /// The theme mode initializes from the persisted GUI config theme and
    /// the capture seed pins an explicit mode.
    #[gpui::test]
    async fn theme_mode_follows_config_and_capture_seed(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, runtime) = test_env();
        {
            let config = env.config.clone();
            runtime.block_on(async {
                let mut guard = config.load_mut().await.unwrap();
                guard.theme = "dark".to_string();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env));
        assert_eq!(
            view.read_with(cx, |view, _| view.theme_mode()),
            ThemeMode::Dark,
            "the config theme initializes the theme state"
        );

        let mut seed = capture_seed();
        seed.theme = ThemeMode::Light;
        view.update(cx, |view, _| view.seed_for_capture(seeded_projects(), seed));
        assert_eq!(
            view.read_with(cx, |view, _| view.theme_mode()),
            ThemeMode::Light,
            "the capture seed pins the theme mode"
        );
    }

    /// The refresh path runs the real core operations (databases,
    /// filesystem) on a real tokio runtime, i.e. work outside the test
    /// scheduler.
    #[gpui::test]
    async fn refresh_loads_real_projects_through_the_core(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        runtime.block_on(async {
            add_projects_from_paths(
                &env.settings,
                &env.io,
                vec![project.to_string_lossy().into_owned()],
            )
            .await
            .unwrap();
        });

        let view = cx.new(|_| ProjectsView::new(env.clone()));
        assert!(view.read_with(cx, |view, _| {
            matches!(view.state, ProjectListState::NotLoaded)
        }));

        view.update(cx, |view, cx| view.refresh(cx));

        // The core operations run on a real tokio runtime outside the gpui
        // test scheduler; the spawned task wakes through its oneshot when
        // the result lands. Drive the scheduler until the list finishes.
        drive_until(cx, "the project list finished loading", |cx| {
            view.read_with(cx, |view, _| {
                matches!(
                    view.state,
                    ProjectListState::Loaded(_) | ProjectListState::Failed(_)
                )
            })
        });

        let loaded = view.read_with(cx, |view, _| match &view.state {
            ProjectListState::Loaded(projects) => projects
                .projects()
                .iter()
                .map(|project| {
                    (
                        project.name().to_string(),
                        project.path().to_string(),
                        project.unity().to_string(),
                        project.is_exists(),
                    )
                })
                .collect::<Vec<_>>(),
            other => panic!("expected a loaded project list, got {other:?}"),
        });
        assert_eq!(
            loaded,
            vec![(
                "Sample".to_string(),
                project.to_string_lossy().into_owned(),
                "2022.3.6f1".to_string(),
                true,
            )],
            "the projects list must show the real project added through the core"
        );
    }

    /// A second launch can arrive before the first window or during setup.
    /// Replay must wait for setup and leave the file open for review.
    #[gpui::test]
    async fn a_batch_parked_before_the_window_replays_into_the_view(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, _runtime) = test_env();
        let root_view: crate::app::RootViewSlot = Arc::new(std::sync::Mutex::new(None));
        let pending: crate::app::PendingArgvSlot = Arc::new(std::sync::Mutex::new(Vec::new()));
        let file = dir.path().join("repos.alcomrepositories");
        let list = "https://example.test/vpm.json";
        std::fs::write(&file, list).unwrap();
        let batch = vec![file.to_string_lossy().into_owned()];

        // A second launch during startup: the batch parks, never drops.
        cx.update(|app| crate::app::route_forwarded_args(&root_view, &pending, app, batch.clone()));
        assert_eq!(pending.lock().unwrap().as_slice(), &[batch][..]);

        let (view, cx) = cx.add_window_view(|_, _| ProjectsView::new(env));
        cx.update(|_, app| {
            *root_view.lock().unwrap() = Some(view.downgrade());
            crate::app::replay_parked_args(&root_view, &pending, app);
        });
        cx.run_until_parked();
        assert!(pending.lock().unwrap().is_empty());
        view.update(cx, |v, cx| {
            assert!(v.setup.is_some());
            assert!(v.packages.is_none());
            assert_eq!(v.incoming.len(), 1);
            v.setup = None;
            cx.notify();
        });
        drive_until(cx, "review the replayed file after setup", |cx| {
            view.read_with(cx, |v, _| {
                v.native_repositories_open()
                    && v.packages.as_ref().is_some_and(|s| {
                        s.sources.list == list
                            && matches!(s.dialog(), Some(PackagesDialog::Import(_)))
                    })
            })
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            let s = v.packages.as_ref().unwrap();
            assert!(s.dialog().is_none());
            assert!(s.groups().custom.is_empty());
        });
    }

    /// Headless pixel smoke test (Linux): renders the full screen with real
    /// text shaping and a real GPU renderer and captures the frame — the
    /// pattern proven by 03-gpui-exploration.md §3.6. The seeded state
    /// renders the whole projects screen (shell, navbar, table card).
    #[cfg(target_os = "linux")]
    #[test]
    fn headless_render_smoke_renders_real_content() {
        use gpui::{AnyWindowHandle, HeadlessAppContext, px, size};

        let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("Noto Sans"));
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
            gpui_platform::current_headless_renderer()
        });

        let dir = tempfile::tempdir().unwrap();
        let io = DefaultEnvironmentIo::new(dir.path().to_path_buf().into_boxed_path());
        let settings = Arc::new(SettingsState::new());
        let runtime = crate::test_support::TestRuntime::new();
        let project = create_test_project(dir.path(), "HeadlessSample");
        let projects = runtime.block_on(async {
            add_projects_from_paths(&settings, &io, vec![project.to_string_lossy().into_owned()])
                .await
                .unwrap();
            get_projects(&settings, &io, Arc::new(LoggingProjectListListener))
                .await
                .unwrap()
        });

        let packages = Arc::new(PackagesState::new());
        let http = alcom_core::state::new_http_client("alcom-gpui-test".to_string());
        let config = Arc::new(runtime.block_on(GuiConfigState::new_load(&io)).unwrap());
        let locales = Arc::new(LocaleSet::embedded().unwrap());
        let window = cx
            .open_window(size(px(640.0), px(240.0)), |_, app| {
                app.new(|_| {
                    let mut view = ProjectsView::new(AppEnv {
                        io,
                        settings,
                        packages,
                        http,
                        config,
                        locales,
                        tokio: runtime.handle().clone(),
                        changes: Arc::new(alcom_core::state::ChangesState::default()),
                        unity_state: Arc::new(alcom_core::state::UnityProjectState::new(
                            alcom_core::os::UnityRuntimeCache::new(),
                        )),
                        unity_hub_update: Arc::new(
                            alcom_core::unity_hub_update::UnityHubUpdateState::new(),
                        ),
                    });
                    view.seed_for_capture(projects, capture_seed());
                    view
                })
            })
            .unwrap();
        let handle: AnyWindowHandle = window.into();

        cx.run_until_parked();
        // Force one draw pass so the captured frame is current (probe pattern).
        cx.update_window(handle, |_, _, _| {}).unwrap();

        let img = cx.capture_screenshot(handle).unwrap();

        // TestWindow renders at scale factor 2.0 by default (03 note §2.7).
        assert_eq!((img.width(), img.height()), (1280, 480));

        // The root background is the light theme's gradient
        // (#d6dbdc → #ffffff): the top corner is the gradient start, and
        // real content (cards, text) diverges from the per-row gradient.
        let start = [0xd6u8, 0xdb, 0xdc];
        let end = [0xffu8, 0xff, 0xff];
        let corner = img.get_pixel(0, 0).0;
        for channel in 0..3 {
            assert!(
                corner[channel].abs_diff(start[channel]) <= 8,
                "top-left corner {corner:?} is not the gradient start {start:?}"
            );
        }
        let mut drawn = 0;
        for y in 0..img.height() {
            let t = y as f32 / (img.height() - 1) as f32;
            for x in 0..img.width() {
                let pixel = img.get_pixel(x, y).0;
                let diverged = (0..3).any(|channel| {
                    let expected =
                        start[channel] as f32 + (end[channel] as f32 - start[channel] as f32) * t;
                    (pixel[channel] as f32 - expected).abs() > 16.0
                });
                if diverged {
                    drawn += 1;
                }
            }
        }
        assert!(
            drawn > 100,
            "expected rendered content, found {drawn} non-background pixels"
        );
    }

    /// The language switcher updates the view immediately and persists the
    /// new language through the GUI config — the old UI's `cycleLanguage`
    /// behavior (`i18next.changeLanguage` + `environmentSetLanguage`).
    #[gpui::test]
    async fn cycle_language_updates_and_persists(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (env, dir, runtime) = test_env();
        // Seed a known language: ja, so one forward cycle lands on ko.
        {
            let config = env.config.clone();
            runtime.block_on(async {
                let mut guard = config.load_mut().await.unwrap();
                guard.language = "ja".to_string();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        assert_eq!(view.read_with(cx, |view, _| view.language), Language::Ja);

        view.update(cx, |view, cx| view.cycle_language(1, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.language),
            Language::Ko,
            "one forward cycle from ja lands on ko"
        );

        // The config I/O runs outside the test scheduler; drive until it
        // lands, then check both the in-memory state and the file.
        drive_until(cx, "the language was persisted", |_| {
            env.config.get().language == "ko"
        });
        let file = std::fs::read_to_string(dir.path().join("vrc-get/gui-config.json")).unwrap();
        assert!(file.contains("\"ko\""), "persisted config: {file}");
    }

    // The drain contract (ticket #053): the per-arm behavior tests at the
    // root-entity interface. The drain is the one behavior-only surface
    // with zero golden coverage — no manifest scenario queues an effect,
    // the error-toast goldens seed via log-entry events — so these tests
    // drive the screens' public APIs, run the same skeleton `render`
    // uses, and assert the root view's reaction. They replace nothing,
    // and they survive future internal refactors of the effect enums by
    // construction: no test constructs an effect variant.

    /// The Language arm: the selector's change queues the effect; the
    /// drain switches the root's language in-frame and the optimistic
    /// write persists it (the old `i18next.changeLanguage` + mutation).
    #[gpui::test]
    async fn drain_language_effect_switches_and_persists(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        // Pin the starting language: the config default follows the
        // system locale.
        {
            let config = env.config.clone();
            runtime.block_on(async {
                let mut guard = config.load_mut().await.unwrap();
                guard.language = "en".to_string();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| view.open_settings(cx));
        view.update(cx, |view, cx| {
            view.settings
                .as_mut()
                .unwrap()
                .set_language("ja".to_string());
            view.drain_settings(cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.language),
            Language::Ja,
            "the drain switches the root's language in-frame"
        );
        // The optimistic write persists (the old mutation).
        drive_until(cx, "the language persisted", |_| {
            env.config.get().language == "ja"
        });
        let file = std::fs::read_to_string(dir.path().join("vrc-get/gui-config.json")).unwrap();
        assert!(file.contains("\"ja\""), "persisted config: {file}");
    }

    /// The Theme arm: the selector's change queues the effect; the drain
    /// switches the root's theme mode in-frame (the old
    /// `document.documentElement.setAttribute("class", …)`).
    #[gpui::test]
    async fn drain_theme_effect_switches_the_mode(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| view.open_settings(cx));
        view.update(cx, |view, cx| {
            view.settings
                .as_mut()
                .unwrap()
                .set_theme("light".to_string());
            view.drain_settings(cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.theme_mode()),
            ThemeMode::Light,
            "the drain switches the root's theme mode in-frame"
        );
    }

    /// The Compact arm: the checkbox's optimistic toggle queues the
    /// effect; the drain flips the root's density (the old root
    /// `data-compact` attribute, set on the write's success).
    #[gpui::test]
    async fn drain_compact_effect_flips_the_density(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| view.open_settings(cx));
        // The setter is a no-op until the settings query lands, so drive
        // until the toggle sticks: every iteration runs the same skeleton
        // `render` uses.
        drive_until(cx, "the compact toggle landed", |cx| {
            view.update(cx, |view, cx| {
                if let Some(screen) = view.settings.as_mut() {
                    screen.set_gui_compact(true);
                }
                view.drain_settings(cx);
            });
            view.read_with(cx, |view, _| view.theme_state.compact())
        });
    }

    /// The Toast arm: a settled operation queues the toast effect; the
    /// drain pushes its stack entry (the old `toastSuccess(tc(key))`).
    #[gpui::test]
    async fn drain_toast_effect_raises_the_stack_entry(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        // Pin the starting language: the config default follows the
        // system locale.
        {
            let config = env.config.clone();
            runtime.block_on(async {
                let mut guard = config.load_mut().await.unwrap();
                guard.language = "en".to_string();
                guard.save().await.unwrap();
            });
        }
        // The cache clear reads the repo-cache folder; create it the way
        // a running app would have.
        std::fs::create_dir_all(dir.path().join("Repos")).unwrap();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| view.open_settings(cx));
        view.update(cx, |view, _cx| {
            view.settings.as_mut().unwrap().clear_package_cache();
        });
        let expected = env
            .locales
            .t(
                Language::En,
                "settings:toast:package cache cleared",
                &Values::new(),
            )
            .into_owned();
        // The clear runs on the real runtime; the drain collects the
        // toast once it lands.
        drive_until(cx, "the toast landed", |cx| {
            view.update(cx, |view, cx| view.drain_settings(cx));
            view.read_with(cx, |view, _| {
                view.toasts.iter().any(|toast| {
                    toast.kind == ToastKind::Success && toast.title == expected.as_str()
                })
            })
        });
    }

    /// The Thrown arm: a queued thrown error surfaces as the error toast —
    /// the shared thrown-error classification is the single source (the
    /// old `toastThrownError`). The fresh environment routes the startup
    /// wizard, whose drain is the setup screen's.
    #[gpui::test]
    async fn drain_thrown_effect_raises_the_error_toast(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        assert!(
            view.read_with(cx, |view, _| view.setup.is_some()),
            "the fresh environment routes the startup wizard"
        );
        view.update(cx, |view, cx| {
            view.setup.as_mut().unwrap().throw(RustError::handleable(
                "the disk is on fire".to_string(),
                alcom_core::error::HandleableRustError::MissingDependencies {
                    dependencies: Vec::new(),
                },
            ));
            view.drain_setup(cx);
        });
        let titles = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .filter(|toast| toast.kind == ToastKind::Error)
                .map(|toast| toast.title.to_string())
                .collect::<Vec<_>>()
        });
        assert!(
            titles.iter().any(|title| title == "the disk is on fire"),
            "the thrown error toasts its raw message: {titles:?}"
        );
    }

    /// The Pick arm: the drain dispatches the native picker; the
    /// simulated selection feeds the screen back, and its settled
    /// operation toasts the success (the old `environmentPick*`
    /// commands' round trip).
    #[gpui::test]
    async fn drain_pick_effect_dispatches_the_picker(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        // Pin the starting language: the config default follows the
        // system locale.
        {
            let config = env.config.clone();
            runtime.block_on(async {
                let mut guard = config.load_mut().await.unwrap();
                guard.language = "en".to_string();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| view.open_settings(cx));
        view.update(cx, |view, cx| {
            view.settings
                .as_mut()
                .unwrap()
                .pick(PickKind::ProjectDefaultPath);
            view.drain_settings(cx);
        });
        // The dispatched task queues the prompt on the test platform;
        // answer it with a picked directory.
        cx.run_until_parked();
        cx.simulate_path_prompt_response(|_| Some(vec![dir.path().join("projects")]));
        let expected = env
            .locales
            .t(
                Language::En,
                "settings:toast:default project path updated",
                &Values::new(),
            )
            .into_owned();
        // The picked path persists on the real runtime; the drain
        // collects the toast once the operation lands.
        drive_until(cx, "the pick toast landed", |cx| {
            view.update(cx, |view, cx| view.drain_settings(cx));
            view.read_with(cx, |view, _| {
                view.toasts.iter().any(|toast| {
                    toast.kind == ToastKind::Success && toast.title == expected.as_str()
                })
            })
        });
    }

    /// The route-leak fix (ticket #058): opening settings closes manage —
    /// the old router unmounts the replaced page. The leak kept manage
    /// alive under the settings route: its drain kept firing toasts and
    /// its menus and dialogs still rendered (the sidebar renders
    /// unconditionally, and no overlay covers it while manage is open).
    #[gpui::test]
    async fn opening_settings_closes_manage(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| view.open_manage("/proj".to_string(), cx));
        assert!(
            view.read_with(cx, |view, _| view.manage.is_some()),
            "the manage screen must be open"
        );
        view.update(cx, |view, cx| view.open_settings(cx));
        assert!(
            view.read_with(cx, |view, _| view.manage.is_none()),
            "opening settings must close manage — the old router unmounts the replaced page"
        );
        assert!(
            view.read_with(cx, |view, _| view.settings.is_some()),
            "the settings screen must be open"
        );
    }

    /// Headless overflow check (Linux, ticket #011): the longest-string
    /// languages (ja, zh_hans) render the screen's longest localized
    /// surface — the failed-load error with a realistic runtime message —
    /// and nothing is painted outside the fixed capture size. gpui clips
    /// quads at draw time but `painted_quads` reports them unclipped, so a
    /// quad escaping the window *is* visible overflow.
    #[cfg(target_os = "linux")]
    #[test]
    fn headless_overflow_ja_zh_hans_stay_inside_the_window() {
        use gpui::{AnyWindowHandle, HeadlessAppContext, px, size};

        // A realistic multi-clause runtime error, like a failed Unity Hub
        // probe; the localized prefix wraps around it.
        let msg = "the Unity Hub did not respond while checking the installed \
                   versions — please retry later (probe timed out after 30s)";

        for language in [Language::Ja, Language::ZhHans] {
            let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("Noto Sans"));
            let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
                gpui_platform::current_headless_renderer()
            });

            let dir = tempfile::tempdir().unwrap();
            let io = DefaultEnvironmentIo::new(dir.path().to_path_buf().into_boxed_path());
            let runtime = crate::test_support::TestRuntime::new();
            let config = {
                let state = runtime.block_on(GuiConfigState::new_load(&io)).unwrap();
                runtime.block_on(async {
                    let mut guard = state.load_mut().await.unwrap();
                    guard.language = language.code().to_string();
                    guard.save().await.unwrap();
                });
                Arc::new(state)
            };
            let locales = Arc::new(LocaleSet::embedded().unwrap());

            let window = cx
                .open_window(size(px(1024.0), px(768.0)), |_, app| {
                    app.new(|_| {
                        let mut view = ProjectsView::new(AppEnv {
                            io,
                            settings: Arc::new(SettingsState::new()),
                            packages: Arc::new(PackagesState::new()),
                            http: alcom_core::state::new_http_client("alcom-gpui-test".to_string()),
                            config: config.clone(),
                            locales: locales.clone(),
                            tokio: runtime.handle().clone(),
                            changes: Arc::new(alcom_core::state::ChangesState::default()),
                            unity_state: Arc::new(alcom_core::state::UnityProjectState::new(
                                alcom_core::os::UnityRuntimeCache::new(),
                            )),
                            unity_hub_update: Arc::new(
                                alcom_core::unity_hub_update::UnityHubUpdateState::new(),
                            ),
                        });
                        view.state = ProjectListState::Failed(msg.to_string());
                        // This test renders the projects shell: the
                        // startup-routed wizard (ticket #018) must not
                        // replace it.
                        view.setup = None;
                        view
                    })
                })
                .unwrap();
            let handle: AnyWindowHandle = window.into();

            cx.run_until_parked();
            // Force one draw pass so the captured frame is current (probe pattern).
            cx.update_window(handle, |_, _, _| {}).unwrap();

            // TestWindow renders at scale factor 2.0: 1024×768 → 2048×1536.
            let img = cx.capture_screenshot(handle).unwrap();
            assert_eq!((img.width(), img.height()), (2048, 1536));

            let quads = cx
                .update_window(handle, |_, window, _| window.painted_quads())
                .unwrap();
            assert!(!quads.is_empty(), "{language:?} painted nothing");
            for quad in &quads {
                let bounds = quad.bounds;
                assert!(
                    bounds.origin.x.0 >= 0.0
                        && bounds.origin.y.0 >= 0.0
                        && bounds.origin.x.0 + bounds.size.width.0 <= 2048.0
                        && bounds.origin.y.0 + bounds.size.height.0 <= 1536.0,
                    "{language:?}: quad {bounds:?} escapes the 2048x1536 window"
                );
            }
        }
    }

    /// The dialog name fields receive keystrokes: the field wrapper
    /// registers the view's input handler against the dialog's field
    /// handle during paint, so typing drives the dialog state.
    #[gpui::test]
    async fn dialog_name_fields_receive_keystrokes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let window = cx.add_window(|_, view_cx| {
            let mut view = ProjectsView::new(env.clone());
            view.seed_for_capture(seeded_projects(), capture_seed());
            view.open_rename_dialog("/home/tester/Projects/MyWorld".to_string(), view_cx);
            view
        });
        cx.run_until_parked();
        let mut vtc = VisualTestContext::from_window(*window, cx);
        // The first frame focuses the field (the old `autoFocus`) and its
        // paint registers the input handler.
        redraw_window(*window, &mut vtc);
        let initial = vtc
            .read_window(&window, |view, cx| match &view.read(cx).dialog {
                Some(ProjectDialog::Rename(state)) => state.name.clone(),
                _ => panic!("the rename dialog must be open"),
            })
            .unwrap();
        vtc.simulate_input("X");
        let typed = vtc
            .read_window(&window, |view, cx| match &view.read(cx).dialog {
                Some(ProjectDialog::Rename(state)) => state.name.clone(),
                _ => panic!("the rename dialog must be open"),
            })
            .unwrap();
        assert_ne!(typed, initial, "typing must reach the rename field");
        assert!(
            typed.contains('X'),
            "the typed character must land: {typed:?}"
        );
    }

    /// The search field receives keystrokes (ticket #058 — the
    /// keystroke-target routing's zero-coverage surface): the Find key's
    /// focus path focuses the field, and typing drives the query through
    /// the input handler's target detection and dispatch.
    #[gpui::test]
    async fn search_field_receives_keystrokes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let window = cx.add_window(|_, _| {
            let mut view = ProjectsView::new(env.clone());
            view.seed_for_capture(seeded_projects(), capture_seed());
            view
        });
        cx.run_until_parked();
        let mut vtc = VisualTestContext::from_window(*window, cx);
        // Draw a frame, focus the field the way the Find key does (the
        // FocusSearch action's handler), and settle: by the time input
        // is simulated, the painted field has registered its input
        // handler against its focus handle.
        redraw_window(*window, &mut vtc);
        let entity = window.root(&mut vtc).unwrap();
        vtc.update(|window, cx| {
            entity.update(cx, |view, cx| view.focus_search(window, cx));
        });
        vtc.run_until_parked();
        // One character into the empty field: gpui delivers plain
        // keystrokes without a replacement range and the field tracks no
        // caret, so where a character lands is pre-existing handler
        // semantics outside this ticket — a single char pins that the
        // keystroke reached the search field's setter regardless.
        vtc.simulate_input("X");
        let query = vtc
            .read_window(&window, |view, cx| view.read(cx).search_query.clone())
            .unwrap();
        assert_eq!(query, "X", "typing must reach the search field");
    }

    /// Several matching installations and no saved selection open the
    /// Unity selector dialog instead of launching — the old
    /// `openUnityWith`'s dialog branch.
    #[gpui::test]
    async fn unity_selector_opens_without_a_saved_selection(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, _| {
            view.seed_for_capture(seeded_projects(), capture_seed());
        });
        view.update(cx, |view, cx| {
            view.launch_with_installations(
                "/home/tester/Projects/MyWorld".to_string(),
                None,
                vec![
                    unity::UnityInstallation {
                        path: "/opt/unity/a".to_string(),
                        version: "2022.3.6f1".to_string(),
                        from_hub: true,
                    },
                    unity::UnityInstallation {
                        path: "/opt/unity/b".to_string(),
                        version: "2022.4.0f1".to_string(),
                        from_hub: false,
                    },
                ],
                cx,
            );
        });
        assert!(view.read_with(cx, |view, _| {
            matches!(view.dialog, Some(ProjectDialog::UnitySelector(_)))
        }));
    }

    /// The open-Unity flow's hub wait — the old `openUnity`'s wait branch:
    /// a non-exact search while a Unity Hub update is in progress toasts
    /// "Loading Unity from Unity Hub...", waits for the update, refetches
    /// the versions and re-searches once. The sentinel-gated fake hub
    /// reports the China alternative, so the re-search opens the
    /// ask-revision dialog.
    #[gpui::test]
    #[cfg(unix)]
    async fn continue_open_unity_waits_for_an_in_progress_hub_update(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, runtime) = test_env();

        // The fake hub: waits for the sentinel, then reports one China
        // editor in the headless hub's `installed at` output format.
        let hub_dir = tempfile::tempdir().unwrap();
        let sentinel = hub_dir.path().join("sentinel");
        let hub_path = fake_unity_hub(
            hub_dir.path(),
            "fake-hub",
            &sentinel,
            "2022.3.62f1c1 (x86_64) installed at /opt/unity/2022.3.62f1c1",
        );

        // Pin the English copy the toast assertion reads, point the
        // settings at the fake hub, and switch the access method.
        {
            let io = env.io.clone();
            runtime.block_on(async {
                {
                    let mut guard = env.config.load_mut().await.unwrap();
                    guard.language = "en".to_string();
                    guard.save().await.unwrap();
                }
                {
                    let mut guard = env.settings.load_mut(&io).await.unwrap();
                    guard.set_unity_hub_path(hub_path.to_str().unwrap());
                    guard.save().await.unwrap();
                }
                {
                    let mut guard = env.config.load_mut().await.unwrap();
                    guard.unity_hub_access_method = UnityHubAccessMethod::CallHub;
                    guard.save().await.unwrap();
                }
            });
        }

        // Start the hub update (as the app-startup trigger does) and let
        // it reach the running state.
        {
            let state = env.unity_hub_update.clone();
            let settings = env.settings.clone();
            let config = env.config.clone();
            let io = env.io.clone();
            runtime.handle().spawn(async move {
                state
                    .update(&settings, &config, &io)
                    .await
                    .expect("the fake hub update succeeds");
            });
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !runtime.block_on(env.unity_hub_update.is_loading_from_unity_hub_in_progress()) {
            assert!(
                std::time::Instant::now() < deadline,
                "the hub update never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| {
            view.continue_open_unity(
                "/home/tester/Projects/MyWorld".to_string(),
                "2022.3.62f1".to_string(),
                None,
                Ok(TauriUnityVersions {
                    unity_paths: Vec::new(),
                    recommended_version: String::new(),
                    install_recommended_version_link: String::new(),
                    recommended_6000_0_version: String::new(),
                    install_recommended_6000_0_version_link: String::new(),
                }),
                Ok(None),
                cx,
            );
        });

        // The old `toastNormal` shows while the update runs.
        drive_until(cx, "the loading toast shows", |cx| {
            view.read_with(cx, |view, _| {
                view.toasts
                    .iter()
                    .any(|toast| &*toast.title == "Loading Unity from Unity Hub...")
            })
        });

        // Let the fake hub report; the update completes and the wait
        // resolves.
        std::fs::write(&sentinel, b"").unwrap();

        // The re-search found the China alternative of the requested
        // version: the ask-revision dialog opens.
        drive_until(cx, "the ask-revision dialog opens", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::UnityAskRevision(_)))
            })
        });
        view.read_with(cx, |view, _| match &view.dialog {
            Some(ProjectDialog::UnityAskRevision(state)) => {
                assert_eq!(state.alternative_version, "2022.3.62f1c1");
                assert!(state.china, "the requested version lacks the increment");
            }
            _ => panic!("the ask-revision dialog must be open"),
        });
    }

    /// The migration re-check refetches through the hub update — P2#3:
    /// the old `useRecheckUnity` runs
    /// `environmentUpdateUnityPathsFromUnityHub` + `environmentUnityVersions`
    /// instead of searching the loaded data. This manage screen never
    /// loads (`load` stays `NotLoaded`), so the re-check can only succeed
    /// through the refresh: the first re-check (an unrelated report) keeps
    /// the dialog open with the not-found warning, the second (the China
    /// alternative of the target) advances to the backup-type dialog.
    #[gpui::test]
    #[cfg(unix)]
    async fn migration_retry_refetches_through_the_hub_update(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, runtime) = test_env();

        // Two sentinel-gated fake hubs: the first reports an unrelated
        // editor (the search still misses), the second the China
        // alternative of the migration target.
        let hub_dir = tempfile::tempdir().unwrap();
        let miss_sentinel = hub_dir.path().join("miss-sentinel");
        let hub_miss = fake_unity_hub(
            hub_dir.path(),
            "fake-hub-miss",
            &miss_sentinel,
            "2019.4.31f1 (x86_64) installed at /opt/unity/2019.4.31f1",
        );
        let hit_sentinel = hub_dir.path().join("hit-sentinel");
        let hub_hit = fake_unity_hub(
            hub_dir.path(),
            "fake-hub-hit",
            &hit_sentinel,
            "2022.3.62f1c1 (x86_64) installed at /opt/unity/2022.3.62f1c1",
        );

        runtime.block_on(async {
            {
                let mut guard = env.config.load_mut().await.unwrap();
                guard.unity_hub_access_method = UnityHubAccessMethod::CallHub;
                guard.save().await.unwrap();
            }
            {
                let mut guard = env.settings.load_mut(&env.io).await.unwrap();
                guard.set_unity_hub_path(hub_miss.to_str().unwrap());
                guard.save().await.unwrap();
            }
        });

        // The manage screen with an unloaded `load` and a flow stuck at
        // the not-found dialog.
        let settings = env.settings.clone();
        let io = env.io.clone();
        let manage_env = env.clone();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, _| {
            let manage = view
                .manage
                .insert(ManageScreen::new("/proj".to_string(), manage_env));
            manage.migration = Some(MigrationFlow::new(
                "2022.3.62f1".to_string(),
                "2021.3.45f1".to_string(),
                true,
                true,
                &TauriUnityVersions {
                    unity_paths: Vec::new(),
                    recommended_version: String::new(),
                    install_recommended_version_link: String::new(),
                    recommended_6000_0_version: String::new(),
                    install_recommended_6000_0_version_link: String::new(),
                },
                "/proj".to_string(),
            ));
        });

        // The first re-check: it runs the refresh itself (the state was
        // idle); the script waits for its sentinel.
        view.update(cx, |view, cx| {
            view.manage.as_mut().unwrap().migration_retry_find_unity(cx);
        });
        assert!(
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .and_then(|manage| manage.migration.as_ref())
                    .is_some_and(|flow| {
                        matches!(
                            flow.phase,
                            MigrationPhase::UnityNotFound {
                                rechecking: true,
                                not_found: false,
                                ..
                            }
                        )
                    })
            }),
            "the re-check marks itself running"
        );
        std::fs::write(&miss_sentinel, b"").unwrap();

        // The refresh ran but the search still misses: the dialog stays
        // open with the not-found warning.
        drive_until(cx, "the re-check marked the miss", |cx| {
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .and_then(|manage| manage.migration.as_ref())
                    .is_some_and(|flow| {
                        matches!(
                            flow.phase,
                            MigrationPhase::UnityNotFound {
                                rechecking: false,
                                not_found: true,
                                ..
                            }
                        )
                    })
            })
        });

        // The second re-check: point the settings at the hub that reports
        // the China alternative.
        let hub_hit_path = hub_hit.to_str().unwrap().to_string();
        runtime.block_on(async {
            let mut guard = settings.load_mut(&io).await.unwrap();
            guard.set_unity_hub_path(&hub_hit_path);
            guard.save().await.unwrap();
        });
        view.update(cx, |view, cx| {
            view.manage.as_mut().unwrap().migration_retry_find_unity(cx);
        });
        std::fs::write(&hit_sentinel, b"").unwrap();

        // The refresh merged the China editor: the search finds it and the
        // flow advances to the backup-type confirmation.
        drive_until(
            cx,
            "the re-check advanced to the backup-type dialog",
            |cx| {
                view.read_with(cx, |view, _| {
                    view.manage
                        .as_ref()
                        .and_then(|manage| manage.migration.as_ref())
                        .is_some_and(|flow| {
                            matches!(flow.phase, MigrationPhase::ConfirmBackup { .. })
                        })
                })
            },
        );
    }

    /// The standalone backup flow through the view (ticket #026): the
    /// manage menu's entry opens the dialog, the background task runs,
    /// and completion closes the dialog with the success toast naming
    /// the archive (the old `!header` promise branch).
    #[gpui::test]
    async fn manage_menu_backup_flow_toasts_the_archive(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let backup_dir = dir.path().join("Backups");
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                let mut guard = settings.load_mut(&io).await.unwrap();
                guard.set_project_backup_path(backup_dir.to_str().unwrap());
                guard.require_save();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_backup_dialog(project.to_string_lossy().into_owned(), cx);
        });
        assert!(
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::Backup(_)))
            }),
            "the backup dialog must be open"
        );

        drive_until(cx, "the backup settled", |cx| {
            view.read_with(cx, |view, _| view.dialog.is_none())
        });

        // The success toast names the archive's file name (the old
        // `nameFromPath(backup_path)`).
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts
                .iter()
                .any(|(kind, title)| { *kind == ToastKind::Success && title.contains("Sample-") }),
            "toasts: {toasts:?}"
        );
        // The archive exists in the configured backup directory.
        let archives: Vec<String> = std::fs::read_dir(&backup_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("Sample-") && name.ends_with(".zip"))
            .collect();
        assert_eq!(archives.len(), 1, "archives: {archives:?}");
    }

    /// Cancelling the standalone backup (the dialog's Cancel): the
    /// worker aborts, the dialog closes with the canceled toast — the
    /// old promise's `"cancelled"` branch — and no completion event
    /// revives it.
    #[gpui::test]
    async fn manage_menu_backup_cancel_closes_and_toasts(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let backup_dir = dir.path().join("Backups");
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                let mut guard = settings.load_mut(&io).await.unwrap();
                guard.set_project_backup_path(backup_dir.to_str().unwrap());
                guard.require_save();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_backup_dialog(project.to_string_lossy().into_owned(), cx);
        });
        view.update(cx, |view, cx| view.cancel_backup_dialog(cx));
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "the cancel must close the dialog"
        );
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts.contains(&(ToastKind::Normal, "Backup was canceled.".to_string())),
            "toasts: {toasts:?}"
        );

        // A completion racing the cancel finds the dialog gone and drops
        // its event: let the wake loop settle, then re-check.
        for _ in 0..10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "the canceled backup must not revive the dialog"
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.toasts.len()),
            1,
            "only the canceled toast"
        );
    }

    /// The manage menu's copy entry navigates to the copy's manage
    /// screen on success (the old `copyProject(projectPath, navigate)`'s
    /// replace-navigation tail), with the success toast.
    #[gpui::test]
    async fn manage_menu_copy_navigates_to_the_copy(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, _runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        // The manage screen shows the source project (the menu's context).
        view.update(cx, |view, cx| {
            view.open_manage(project.to_string_lossy().into_owned(), cx);
        });
        // The menu entry: the copy dialog with navigate-on-success.
        view.update(cx, |view, cx| {
            view.open_copy_dialog(project.to_string_lossy().into_owned(), true, cx);
        });
        // Pin the name check (the capture-harness pattern): bump the
        // generation so the debounced real check goes stale.
        view.update(cx, |view, _| {
            view.copy_check_generation += 1;
            if let Some(ProjectDialog::Copy(state)) = &mut view.dialog {
                state.check = dialogs::CopyNameCheck::Done(
                    alcom_core::project_name::TauriProjectDirCheckResult::Ok,
                );
            }
        });
        view.update(cx, |view, cx| view.copy_create(cx));
        let new_path = dir.path().join("Sample-Copy");
        drive_until(cx, "the copy settled", |cx| {
            view.read_with(cx, |view, _| view.dialog.is_none())
        });
        // The navigation remounted the manage screen on the copy.
        view.read_with(cx, |view, _| {
            assert_eq!(
                view.manage
                    .as_ref()
                    .map(|manage| manage.project_path.as_str()),
                Some(new_path.to_str().unwrap()),
            );
        });
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts.iter().any(|(kind, title)| {
                *kind == ToastKind::Success && title.contains("Successfully copied project Sample")
            }),
            "toasts: {toasts:?}"
        );
    }

    /// The launch-options dialog opens after the old flow's two fetches
    /// (ticket #029): the project's custom arguments and the environment's
    /// defaults — the saved list seeds the editable state (`customize`
    /// true, the args exact), the old `ProjectButton.onChangeLaunchOptions`.
    #[gpui::test]
    async fn launch_options_dialog_opens_with_the_fetched_arguments(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
                set_custom_unity_args(&io, path.clone(), Some(vec!["-batchmode".to_string()]))
                    .await
                    .unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_launch_options_dialog(path.clone(), cx);
        });
        drive_until(cx, "the launch-options dialog opened", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::LaunchOptions(_)))
            })
        });
        view.read_with(cx, |view, _| {
            let Some(ProjectDialog::LaunchOptions(state)) = &view.dialog else {
                unreachable!()
            };
            assert_eq!(state.project_path, path);
            assert!(state.dialog.customize, "saved custom args customize");
            assert_eq!(state.dialog.args, ["-batchmode".to_string()]);
            assert_eq!(
                state.dialog.current_value(),
                Some(vec!["-batchmode".to_string()])
            );
        });
    }

    /// Cancelling the launch-options dialog persists nothing (the old
    /// `dialog.close(false)` early-return): the input edits die with the
    /// dialog and no toast raises.
    #[gpui::test]
    async fn launch_options_cancel_persists_nothing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
                set_custom_unity_args(&io, path.clone(), Some(vec!["-batchmode".to_string()]))
                    .await
                    .unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_launch_options_dialog(path.clone(), cx);
        });
        drive_until(cx, "the launch-options dialog opened", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::LaunchOptions(_)))
            })
        });
        // An input edit (the old `reorderableListContext.update`).
        view.update(cx, |view, cx| {
            view.set_launch_option_arg(0, "-changed", cx);
        });
        view.update(cx, |view, cx| view.launch_options_cancel(cx));
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "the cancel must close the dialog"
        );
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the cancel must not toast"
        );
        // The saved list is untouched.
        let saved = runtime
            .block_on(get_custom_unity_args(&env.io, path.clone()))
            .unwrap();
        assert_eq!(saved, Some(vec!["-batchmode".to_string()]));
    }

    /// Saving the launch-options dialog persists the edited list through
    /// the core and raises no toast (the old flow's unawaited tail — a
    /// success toasts nothing).
    #[gpui::test]
    async fn launch_options_save_persists_the_list_without_toasting(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
                set_custom_unity_args(&io, path.clone(), Some(vec!["-batchmode".to_string()]))
                    .await
                    .unwrap();
            });
        }
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = ProjectsView::new(env.clone());
            view.setup = None;
            view.state = ProjectListState::Loaded(seeded_projects());
            view.open_launch_options_dialog(path.clone(), cx);
            view
        });
        cx.simulate_resize(gpui::size(px(960.), px(760.)));
        let wait_for_editor = |cx: &mut gpui::VisualTestContext| {
            drive_until(cx, "the launch-options dialog opened", |cx| {
                view.read_with(cx, |v, _| {
                    matches!(v.dialog, Some(ProjectDialog::LaunchOptions(_)))
                })
            });
            cx.run_until_parked();
        };
        wait_for_editor(cx);
        let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            let pos = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"))
                .center();
            cx.simulate_click(pos, gpui::Modifiers::default());
            cx.run_until_parked();
        };
        click(cx, "launch-field-0");
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("-nographics");
        click(cx, "add-option");
        click(cx, "save-options");
        assert!(
            cx.debug_bounds("launch-field-1").is_some(),
            "empty rows block Save"
        );
        click(cx, "launch-field-1");
        cx.simulate_input("-logFile");
        click(cx, "option-Insert-1");
        cx.simulate_input("/home/creator/Unity Logs/Editor.log");
        click(cx, "option-Down-0");
        click(cx, "option-Up-1");
        click(cx, "save-options");
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "the save must close the dialog"
        );
        let expected = Some(Some(vec![
            "-nographics".to_string(),
            "-logFile".into(),
            "/home/creator/Unity Logs/Editor.log".into(),
        ]));
        let settled = settle_read_back!(
            cx,
            &runtime,
            &env.io,
            &path,
            &expected,
            get_custom_unity_args
        );
        assert_eq!(settled, expected, "the saved list must persist");
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the save must not toast"
        );
        view.update(cx, |v, cx| v.open_launch_options_dialog(path.clone(), cx));
        wait_for_editor(cx);
        view.read_with(cx, |v, _| {
            let Some(ProjectDialog::LaunchOptions(d)) = &v.dialog else {
                panic!()
            };
            assert_eq!(Some(d.dialog.current_value()), expected);
            assert_eq!(v.launch_options_fhs.len(), 3);
        });
    }

    /// Saving from the default view persists `null` (the old
    /// `currentValue`: `customize ? args : null`) — toggling off the
    /// customization clears the saved list.
    #[gpui::test]
    async fn launch_options_save_from_default_persists_null(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
                set_custom_unity_args(&io, path.clone(), Some(vec!["-removed".to_string()]))
                    .await
                    .unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_launch_options_dialog(path.clone(), cx);
        });
        drive_until(cx, "the launch-options dialog opened", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::LaunchOptions(_)))
            })
        });
        // The toggle: the old `setCustomizeCommandline(false)`.
        view.update(cx, |view, _| {
            if let Some(ProjectDialog::LaunchOptions(state)) = &mut view.dialog {
                state.dialog.customize = false;
            }
        });
        view.update(cx, |view, cx| view.launch_options_save(cx));
        // Settle + read back: the cleared list persists as `null`.
        let settled = settle_read_back!(
            cx,
            &runtime,
            &env.io,
            &path,
            &Some(None),
            get_custom_unity_args
        );
        assert_eq!(settled, Some(None), "the cleared list must persist");
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the save must not toast"
        );
    }

    /// A failed fetch opens no dialog: the corrupt litedb breaks
    /// `start_no_migration` inside the fetch, and the old flow's
    /// unhandled rejection is console-only — no dialog, no toast.
    #[gpui::test]
    async fn launch_options_open_failure_raises_no_dialog(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
            });
        }
        // Corrupt the litedb so every `start_no_migration` fails: the
        // parser crops sub-page garbage to a valid empty file, so the
        // corruption is a full page of 0xFF — the page id fails the
        // parser's index check.
        std::fs::write(dir.path().join("vcc.liteDb"), vec![0xFF; 8192]).unwrap();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_launch_options_dialog(path.clone(), cx);
        });
        // Pump rounds for the failing fetch to raise any dialog or toast.
        for _ in 0..10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "a failed fetch must not open the dialog"
        );
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "a failed fetch must not toast"
        );
    }

    /// A failed save stays silent: the dialog closes regardless (the old
    /// flow closes before its unawaited write), and the corrupt litedb
    /// breaks the write with a console-only rejection — no toast.
    #[gpui::test]
    async fn launch_options_save_failure_is_silent(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                add_projects_from_paths(&settings, &io, vec![path.clone()])
                    .await
                    .unwrap();
                set_custom_unity_args(&io, path.clone(), Some(vec!["-batchmode".to_string()]))
                    .await
                    .unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_launch_options_dialog(path.clone(), cx);
        });
        drive_until(cx, "the launch-options dialog opened", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::LaunchOptions(_)))
            })
        });
        // Corrupt the litedb between the open and the save: the spawned
        // write then fails in `start_no_migration` (a full 0xFF page —
        // sub-page garbage parses as an empty valid file, see the
        // fetch-failure test's note).
        std::fs::write(dir.path().join("vcc.liteDb"), vec![0xFF; 8192]).unwrap();
        view.update(cx, |view, cx| {
            view.set_launch_option_arg(0, "-nographics", cx);
        });
        view.update(cx, |view, cx| view.launch_options_save(cx));
        assert!(
            view.read_with(cx, |view, _| view.dialog.is_none()),
            "the save must close the dialog even when the write fails"
        );
        // Pump rounds for the failed write to raise any toast.
        for _ in 0..10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "a failed save must not toast"
        );
    }
    /// The manage menu's remove entry: the confirmation hardcodes
    /// `is_exists: true` (the old manage flow), Cancel closes without
    /// touching anything, and a successful removal navigates back to the
    /// list (the old `router.history.back()`) with the success toast —
    /// the directory itself stays (remove-from-list only).
    #[gpui::test]
    async fn manage_menu_remove_confirms_and_navigates_on_success(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        runtime
            .block_on(add_projects_from_paths(
                &env.settings,
                &env.io,
                vec![path.clone()],
            ))
            .unwrap();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| view.open_manage(path.clone(), cx));

        // The menu entry opens the confirmation.
        view.update(cx, |view, cx| {
            view.open_remove_dialog(path.clone(), true, cx);
        });
        view.read_with(cx, |view, _| {
            let Some(ProjectDialog::Remove(state)) = &view.dialog else {
                panic!("the remove dialog must be open")
            };
            assert!(state.is_exists, "the manage entry hardcodes is_exists");
        });

        // Cancel: the dialog's close handler — nothing runs, no toast.
        view.update(cx, |view, _| view.dialog = None);
        assert!(project.exists(), "the cancel must keep the directory");
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the cancel must not toast"
        );

        // Re-open and confirm the removal.
        view.update(cx, |view, cx| {
            view.open_remove_dialog(path.clone(), true, cx);
        });
        view.update(cx, |view, cx| view.remove_from_list(false, cx));
        drive_until(cx, "the removal settled", |cx| {
            view.read_with(cx, |view, _| view.dialog.is_none() && view.manage.is_none())
        });
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts.iter().any(|(kind, title)| {
                *kind == ToastKind::Success && title.contains("Project was removed")
            }),
            "toasts: {toasts:?}"
        );
        assert!(project.exists(), "remove-from-list keeps the directory");
    }

    /// A removal whose path is not in the list throws "project not
    /// found" — unrecoverable, so the old thrown-error toast skips
    /// silently: the dialog closes, no toast raises, and the manage
    /// screen stays (the navigation only rides a success).
    #[gpui::test]
    async fn manage_menu_remove_failure_keeps_manage_silent(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        runtime
            .block_on(add_projects_from_paths(
                &env.settings,
                &env.io,
                vec![path.clone()],
            ))
            .unwrap();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| view.open_manage(path.clone(), cx));

        // The menu entry targets a path the list does not know.
        let missing = dir.path().join("Missing").to_string_lossy().into_owned();
        view.update(cx, |view, cx| {
            view.open_remove_dialog(missing, true, cx);
        });
        view.update(cx, |view, cx| view.remove_from_list(false, cx));
        drive_until(cx, "the failed removal settled", |cx| {
            view.read_with(cx, |view, _| view.dialog.is_none())
        });
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the unrecoverable error must skip the toast"
        );
        assert!(
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .is_some_and(|manage| manage.project_path == path)
            }),
            "the manage screen must stay on a failed removal"
        );
    }

    /// The manage menu's "set display name" reuses the shared rename
    /// dialog (ticket #013's single implementation): the input starts at
    /// the project's display name, Cancel closes without persisting, and
    /// Save closes with the success toast while the manage screen refetches
    /// (the old entry's details invalidation — the fixture path is not
    /// registered, so the core call fails and only logs, as the old
    /// unawaited mutation did).
    #[gpui::test]
    async fn manage_menu_rename_reuses_the_shared_dialog(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.seed_for_capture(seeded_projects(), capture_seed());
        });
        let path = "/home/tester/Projects/MyWorld".to_string();
        view.update(cx, |view, cx| view.open_manage(path.clone(), cx));

        // The entry opens the shared dialog seeded with the display name.
        view.update(cx, |view, cx| view.open_rename_dialog(path.clone(), cx));
        view.read_with(cx, |view, _| {
            let Some(ProjectDialog::Rename(state)) = &view.dialog else {
                panic!("the rename dialog must be open")
            };
            assert_eq!(state.initial, "My Cool World");
            assert_eq!(state.name, "My Cool World");
        });

        // Cancel closes without persisting.
        view.update(cx, |view, cx| {
            if let Some(ProjectDialog::Rename(state)) = &mut view.dialog {
                state.name = "Discarded".to_string();
            }
            view.dialog = None;
            cx.notify();
        });
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the cancel must not toast"
        );

        // Save: the dialog closes, the toast raises, and the manage
        // screen stays (its refetch re-runs the load).
        view.update(cx, |view, cx| view.open_rename_dialog(path.clone(), cx));
        view.update(cx, |view, cx| {
            if let Some(ProjectDialog::Rename(state)) = &mut view.dialog {
                state.name = "Renamed World".to_string();
            }
            view.rename_save(cx);
        });
        view.read_with(cx, |view, _| {
            assert!(view.dialog.is_none(), "the save must close the dialog");
            assert_eq!(
                view.manage
                    .as_ref()
                    .map(|manage| manage.project_path.as_str()),
                Some(path.as_str()),
                "the manage screen must stay"
            );
        });
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts.iter().any(|(kind, title)| {
                *kind == ToastKind::Success && title.contains("Project display name changed")
            }),
            "toasts: {toasts:?}"
        );
    }

    /// The manage menu's "open directory" on a missing directory is a
    /// safe no-op (the old `utilOpen(path, "ErrorIfNotExists")` rejects
    /// before spawning anything): no dialog, no toast. The existing
    /// directory's branch spawns the OS file manager and stays untested.
    #[gpui::test]
    async fn manage_menu_open_directory_missing_is_a_noop(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        let missing = "/nonexistent/Project".to_string();
        view.update(cx, |view, _| view.menu_open_directory(missing));
        assert!(view.read_with(cx, |view, _| view.dialog.is_none()));
        assert!(view.read_with(cx, |view, _| view.toasts.is_empty()));
    }

    /// The list-row BACKUP button's flow on failure (ticket #029 wires
    /// the button to the shared standalone dialog): the configured backup
    /// path is a regular file, so the directory creation fails and the
    /// dialog closes with the localized error toast.
    #[gpui::test]
    async fn row_backup_failure_toasts_the_error(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        // A regular file where the backup directory should be.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").unwrap();
        {
            let settings = env.settings.clone();
            let io = env.io.clone();
            runtime.block_on(async {
                let mut guard = settings.load_mut(&io).await.unwrap();
                guard.set_project_backup_path(blocker.to_str().unwrap());
                guard.require_save();
                guard.save().await.unwrap();
            });
        }
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            view.open_backup_dialog(project.to_string_lossy().into_owned(), cx);
        });
        drive_until(cx, "the failed backup settled", |cx| {
            view.read_with(cx, |view, _| view.dialog.is_none())
        });
        let toasts = view.read_with(cx, |view, _| {
            view.toasts
                .iter()
                .map(|toast| (toast.kind, toast.title.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            toasts.iter().any(|(kind, title)| {
                *kind == ToastKind::Error && title.contains("Failed to create directory")
            }),
            "toasts: {toasts:?}"
        );
    }

    /// The manage menu's forget-unity-path entry (ticket #030): the menu
    /// open refetches the saved path (the old remounted
    /// `projectGetUnityPath` query), the entry shows while a path is
    /// saved, and picking it clears the override with the success toast —
    /// the old `setUnityPath.mutate(null)` + `projects:toast:forgot unity
    /// path`.
    #[gpui::test]
    async fn manage_menu_forget_unity_path_shows_and_clears(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        runtime.block_on(async {
            add_projects_from_paths(&env.settings, &env.io, vec![path.clone()])
                .await
                .unwrap();
            // The old `projectSetUnityPath(projectPath, unityPath)`.
            set_unity_path(&env.io, path.clone(), Some("/opt/unity".to_string()))
                .await
                .unwrap();
        });
        // The manage screen with an unloaded `load`: the entry's flow
        // reads only the saved-path state, never the four queries.
        let manage_env = env.clone();
        let io = env.io.clone();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| {
            let manage = view
                .manage
                .insert(ManageScreen::new(path.clone(), manage_env));
            manage.refresh_project_unity_path(cx);
        });

        // The menu open's refetch loads the saved path: the entry shows.
        drive_until(cx, "the saved Unity path loaded", |cx| {
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .is_some_and(|manage| manage.project_unity_path.is_some())
            })
        });
        let saved = view.read_with(cx, |view, _| {
            view.manage
                .as_ref()
                .and_then(|manage| manage.project_unity_path.clone())
        });
        assert!(
            saved.as_ref().is_some_and(|saved| saved.is_some()),
            "the saved path must load: {saved:?}"
        );
        assert!(
            crate::manage::render::project_menu_keys(&saved)
                .contains(&"projects:menuitem:forget unity path"),
            "the entry must show while a path is saved"
        );

        // Picking the entry clears the saved path: the old `onMutate`'s
        // optimistic update hides the entry at once.
        view.update(cx, |view, cx| {
            view.manage
                .as_mut()
                .unwrap()
                .forget_unity_path(Language::En, cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .and_then(|manage| manage.project_unity_path.clone())
            }),
            Some(None),
            "the optimistic update must hide the entry at once"
        );

        // The success toast (the old `onSuccess`).
        drive_until(cx, "the forget toast raised", |cx| {
            view.read_with(cx, |view, _| {
                view.toasts.iter().any(|toast| {
                    toast.kind == ToastKind::Success
                        && toast.title == "Forgot Unity for this project."
                })
            })
        });

        // The core state is cleared (the persistence round trip).
        let settled = settle_read_back!(cx, &runtime, &io, &path, &Some(None), get_unity_path);
        assert_eq!(settled, Some(None), "the forgotten path must not persist");
    }

    /// The forget entry's failure path: with the vcc database corrupted
    /// the write fails unrecoverably — the old `toastThrownError` skips
    /// Unrecoverable silently, and the old `onError` rolls the optimistic
    /// update back (the saved value returns).
    #[gpui::test]
    async fn manage_menu_forget_unity_path_failure_restores_silently(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, runtime) = test_env();
        let project = create_test_project(dir.path(), "Sample");
        let path = project.to_string_lossy().into_owned();
        runtime.block_on(async {
            add_projects_from_paths(&env.settings, &env.io, vec![path.clone()])
                .await
                .unwrap();
            set_unity_path(&env.io, path.clone(), Some("/opt/unity".to_string()))
                .await
                .unwrap();
        });
        let manage_env = env.clone();
        let view = cx.new(|_| ProjectsView::new(env));
        view.update(cx, |view, cx| {
            let manage = view
                .manage
                .insert(ManageScreen::new(path.clone(), manage_env));
            manage.refresh_project_unity_path(cx);
        });
        drive_until(cx, "the saved Unity path loaded", |cx| {
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .is_some_and(|manage| manage.project_unity_path.is_some())
            })
        });

        // Corrupt the vcc database: every core write from here fails.
        std::fs::write(
            dir.path().join("vrc-get/vrc-get.db"),
            vec![0xabu8; 16 * 1024],
        )
        .unwrap();

        view.update(cx, |view, cx| {
            view.manage
                .as_mut()
                .unwrap()
                .forget_unity_path(Language::En, cx);
        });
        // The rollback: the optimistic clear restores the saved value.
        drive_until(cx, "the failed forget rolled back", |cx| {
            view.read_with(cx, |view, _| {
                view.manage
                    .as_ref()
                    .and_then(|manage| manage.project_unity_path.clone())
                    .is_some_and(|saved| saved.is_some())
            })
        });
        // Unrecoverable skips the thrown-error toast — settle, then
        // re-check.
        for _ in 0..10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            view.read_with(cx, |view, _| view.toasts.is_empty()),
            "the unrecoverable failure must skip the toast"
        );
    }

    /// Seeds a manage screen whose migration waits behind the dependency
    /// dialog, and opens that dialog with `origin` (the old
    /// `dialog.ask(MissingUnityDependencyDialog, …)` results).
    fn seed_dependency_dialog(view: &mut ProjectsView, env: AppEnv, origin: UnityDependencyOrigin) {
        let manage_env = env.clone();
        let manage = view
            .manage
            .insert(ManageScreen::new("/proj".to_string(), manage_env));
        manage.migration = Some(MigrationFlow::new(
            "2022.3.62f1".to_string(),
            "2021.3.45f1".to_string(),
            true,
            true,
            &TauriUnityVersions {
                unity_paths: Vec::new(),
                recommended_version: String::new(),
                install_recommended_version_link: String::new(),
                recommended_6000_0_version: String::new(),
                install_recommended_6000_0_version_link: String::new(),
            },
            "/proj".to_string(),
        ));
        view.dialog = Some(ProjectDialog::UnityDependency(
            UnityDependencyDialogState::new(
                origin,
                "/opt/unity/a".to_string(),
                Some("2022.3.62f1".to_string()),
                MissingUnityDependency::Rosetta,
            ),
        ));
    }

    /// Seam A visibility: the create button opens the create-project
    /// dialog (the old `environmentProjectCreationInformation` →
    /// `showDialog(EnteringInformation)`).
    #[gpui::test]
    async fn create_button_opens_the_create_dialog(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let (view, cx) = cx.add_window_view(|_, _| ProjectsView::new(env));
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.native_library_open()));
        let exit = cx.debug_bounds("exit-setup").unwrap().center();
        cx.simulate_click(exit, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.native_library_open()));
        view.update(cx, |view, cx| view.start_create_project(cx));
        drive_until(cx, "the create dialog opened", |cx| {
            view.read_with(cx, |view, _| {
                matches!(view.dialog, Some(ProjectDialog::Create(_)))
            })
        });
    }

    /// Seam A visibility: the chevron's menu open state and the screen's
    /// single-open coordinator (the old radix menus dismiss each other):
    /// opening the chevron, grid-sort, or row menu closes the siblings.
    #[gpui::test]
    async fn create_menu_coordinator_single_open(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env));

        // Opening the chevron menu closes the grid-sort and row menus.
        view.update(cx, |view, cx| {
            view.grid_sort_menu_open = true;
            view.open_project_menu("/p/1".to_string(), None, cx);
            view.set_create_menu_open(true, cx);
        });
        assert!(
            view.read_with(cx, |view, _| view.create_menu_open),
            "the chevron menu opens"
        );
        assert!(
            !view.read_with(cx, |view, _| view.grid_sort_menu_open),
            "the chevron menu closes the grid-sort menu"
        );
        assert!(
            view.read_with(cx, |view, _| view.open_menu.is_none()),
            "the chevron menu closes the row menu"
        );

        // The grid-sort select closes the chevron menu when it opens.
        view.update(cx, |view, cx| {
            view.set_create_menu_open(true, cx);
            view.set_grid_sort_menu_open(true, cx);
        });
        assert!(view.read_with(cx, |view, _| view.grid_sort_menu_open));
        assert!(
            !view.read_with(cx, |view, _| view.create_menu_open),
            "the grid-sort menu closes the chevron menu"
        );

        // The row menu closes both siblings.
        view.update(cx, |view, cx| {
            view.set_create_menu_open(true, cx);
            view.set_grid_sort_menu_open(true, cx);
            view.open_project_menu("/p/1".to_string(), None, cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.open_menu.clone()),
            Some(("/p/1".to_string(), None)),
            "the row menu opens"
        );
        assert!(
            !view.read_with(cx, |view, _| view.create_menu_open),
            "the row menu closes the chevron menu"
        );
        assert!(
            !view.read_with(cx, |view, _| view.grid_sort_menu_open),
            "the row menu closes the grid-sort menu"
        );
    }

    /// Seam B continuation: continuing a migration-origin dialog runs
    /// the old flow's fallthrough past `-unity-migration.tsx:135`'s
    /// `return` — the VRChat migration (no backup type chosen) starts.
    #[gpui::test]
    async fn dependency_continue_advances_the_migration(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            seed_dependency_dialog(view, env.clone(), UnityDependencyOrigin::Migration)
        });
        view.update(cx, |view, cx| view.unity_dependency_continue(cx));
        assert!(view.read_with(cx, |view, _| {
            view.manage
                .as_ref()
                .and_then(|manage| manage.migration.as_ref())
                .is_some_and(|flow| matches!(flow.phase, MigrationPhase::Migrating { .. }))
        }));
    }

    /// Seam B continuation: closing a migration-origin dialog drops the
    /// flow (the old bare `return` at `-unity-migration.tsx:135`).
    #[gpui::test]
    async fn dependency_close_drops_the_migration(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            seed_dependency_dialog(view, env.clone(), UnityDependencyOrigin::Migration)
        });
        view.update(cx, |view, cx| view.unity_dependency_close(cx));
        assert!(view.read_with(cx, |view, _| {
            view.dialog.is_none()
                && view
                    .manage
                    .as_ref()
                    .and_then(|manage| manage.migration.as_ref())
                    .is_none()
        }));
    }

    /// Review regression: a launch-origin dialog's Close must not cancel
    /// an in-progress migration — the old UI's two `confirmUnityDependencies`
    /// flows (`open-unity.tsx:173`, `-unity-migration.tsx:129`) are
    /// independent dialogs.
    #[gpui::test]
    async fn launch_origin_close_keeps_the_migration(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            seed_dependency_dialog(
                view,
                env.clone(),
                UnityDependencyOrigin::Launch {
                    project_path: "/proj".to_string(),
                },
            )
        });
        view.update(cx, |view, cx| view.unity_dependency_close(cx));
        assert!(view.read_with(cx, |view, _| {
            view.dialog.is_none()
                && view
                    .manage
                    .as_ref()
                    .and_then(|manage| manage.migration.as_ref())
                    .is_some()
        }));
    }

    /// Seam B continuation via the re-check loop: a re-check that finds
    /// nothing missing continues the flow (the old `confirm` resolving
    /// true through `unity-dependency.tsx:78`'s `dialog.ask`).
    #[gpui::test]
    async fn dependency_recheck_with_nothing_missing_continues(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            seed_dependency_dialog(view, env.clone(), UnityDependencyOrigin::Migration)
        });
        view.update(cx, |view, cx| view.unity_dependency_recheck(cx));
        drive_until(cx, "the re-check continued the flow", |cx| {
            view.read_with(cx, |view, _| {
                view.dialog.is_none()
                    && view
                        .manage
                        .as_ref()
                        .and_then(|manage| manage.migration.as_ref())
                        .is_some_and(|flow| !matches!(flow.phase, MigrationPhase::DependencyDialog))
            })
        });
    }

    #[gpui::test]
    async fn cancelled_dependency_check_cannot_continue_a_new_dialog(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, cx| {
            seed_dependency_dialog(view, env.clone(), UnityDependencyOrigin::Migration);
            view.unity_dependency_recheck(cx);
            view.unity_dependency_close(cx);
            // Reopening the same editor must still need a fresh check.
            seed_dependency_dialog(view, env.clone(), UnityDependencyOrigin::Migration);
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            let Some(ProjectDialog::UnityDependency(d)) = &view.dialog else {
                panic!("the new dialog should still be open");
            };
            assert_eq!(d.step, DependencyStep::Initial);
            assert!(!d.busy());
        });
    }

    /// The migration dependency chain never drops batch mode (#027;
    /// UUM-104562): the gate — the old `{ batchMode: true }` at
    /// `-unity-migration.tsx:133` — settles a missing dependency into the
    /// fix-up-dialog effect, and the effect seeds the dialog with the
    /// migration origin, whose `batch_mode` the dialog's re-check threads
    /// into the next check. Launch semantics anywhere in the chain would
    /// let the Rosetta check be skipped in the batch-mode migration —
    /// Unity's own prompt there is cancelled, crashing the editor.
    #[gpui::test]
    async fn migration_dependency_chain_keeps_batch_mode(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            let manage = view
                .manage
                .insert(ManageScreen::new("/proj".to_string(), env.clone()));
            manage.migration = Some(MigrationFlow::new(
                "2022.3.62f1".to_string(),
                "2021.3.45f1".to_string(),
                true,
                true,
                &TauriUnityVersions {
                    unity_paths: Vec::new(),
                    recommended_version: String::new(),
                    install_recommended_version_link: String::new(),
                    recommended_6000_0_version: String::new(),
                    install_recommended_6000_0_version_link: String::new(),
                },
                "/proj".to_string(),
            ));
            // Park the flow at the dependency gate with the check's
            // settle queued: a missing Rosetta dependency.
            let flow = manage.migration.as_mut().unwrap();
            flow.unity_path = Some("/opt/unity/a".to_string());
            flow.unity_version = Some("2022.3.62f1".to_string());
            flow.phase = MigrationPhase::ConfirmDeps {
                queue: vec![TaskEvent::Finished(Ok(Some(
                    MissingUnityDependency::Rosetta,
                )))],
            };
        });

        // The gate's settle emits the dialog effect and parks the flow.
        let effects = view.update(cx, |view, cx| {
            let manage = view.manage.as_mut().unwrap();
            manage.drain_migration(&view.env.locales, view.language, cx)
        });
        view.read_with(cx, |view, _| {
            let flow = view
                .manage
                .as_ref()
                .and_then(|manage| manage.migration.as_ref())
                .expect("the flow survives the drain");
            assert!(
                matches!(flow.phase, MigrationPhase::DependencyDialog),
                "the flow waits behind the dialog"
            );
        });
        assert_eq!(
            effects.len(),
            1,
            "the gate's settle must emit exactly the dependency-dialog effect"
        );
        let ManageEffect::OpenDependencyDialog {
            unity_path,
            unity_version,
            missing,
        } = &effects[0]
        else {
            panic!("expected the dependency-dialog effect");
        };
        assert_eq!(unity_path, "/opt/unity/a");
        assert_eq!(unity_version.as_deref(), Some("2022.3.62f1"));
        assert!(matches!(missing, MissingUnityDependency::Rosetta));

        // The effect's seeding: the migration origin carries batch mode —
        // the value the dialog's re-check threads into the next check.
        view.update(cx, |view, _| {
            view.open_migration_dependency_dialog(
                "/opt/unity/a".to_string(),
                Some("2022.3.62f1".to_string()),
                MissingUnityDependency::Rosetta,
            );
        });
        view.read_with(cx, |view, _| match &view.dialog {
            Some(ProjectDialog::UnityDependency(state)) => assert!(
                state.origin.batch_mode(),
                "the migration dependency dialog must check in batch mode"
            ),
            _ => panic!("the fix-up dialog must be open"),
        });
    }

    /// Seam B action effect: "Continue and Don't Ask Again" persists the
    /// Ignore action to the config (the old `setLibxml2MissingAction("Ignore")`
    /// at `unity-dependency.tsx:139`) before the continue runs.
    #[gpui::test]
    async fn always_continue_persists_the_ignore_action(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        view.update(cx, |view, _| {
            view.dialog = Some(ProjectDialog::UnityDependency(
                UnityDependencyDialogState::new(
                    UnityDependencyOrigin::Launch {
                        project_path: "/proj".to_string(),
                    },
                    "/opt/unity/a".to_string(),
                    Some("2022.3.62f1".to_string()),
                    MissingUnityDependency::Libxml2 {
                        solutions: Vec::new(),
                    },
                ),
            ));
        });
        view.update(cx, |view, cx| view.unity_dependency_always_continue(cx));
        drive_until(
            cx,
            "the Ignore action persisted and the flow continued",
            |cx| {
                env.config.get().libxml2_missing_action == Libxml2MissingAction::Ignore
                    && view.read_with(cx, |view, _| view.dialog.is_none())
            },
        );
        // The continue's launch spawn must settle before the runtime
        // drops — a pending sqlite task would panic on cancellation.
        for _ in 0..10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Builds a matrix project with the given on-disk flags: `menu_items`
    /// reads `is_exists`/`is_valid` from the payload, not the filesystem.
    fn matrix_project(exists: bool, valid: bool) -> TauriProject {
        serde_json::from_value(serde_json::json!({
            "name": "MatrixWorld",
            "path": "/home/tester/Projects/MatrixWorld",
            "project_type": "Worlds",
            "unity": "2022.3.62f1",
            "unity_revision": null,
            "last_modified": NOW_MS,
            "created_at": NOW_MS,
            "display_name": null,
            "favorite": false,
            "is_exists": exists,
            "is_valid": valid
        }))
        .unwrap()
    }

    /// The row menu's disable rules as a 16-row matrix: open follows
    /// `removed || loading` in both views, display follows
    /// `removed || !valid`, remove follows `loading`; copy is the one
    /// divergence — the table disables on `removed || !valid`, the grid on
    /// `!valid` alone, so a removed-but-valid project disables only in the
    /// table.
    #[gpui::test]
    async fn row_menu_disable_rules(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let view = cx.new(|_| ProjectsView::new(env.clone()));
        let language = view.read_with(cx, |view, _| view.language);
        let weak = view.downgrade();

        // (exists, valid, loading, grid) → [open, copy, display, remove]
        let matrix = [
            ((true, true, false, false), [false, false, false, false]),
            ((true, true, false, true), [false, false, false, false]),
            ((true, true, true, false), [true, false, false, true]),
            ((true, true, true, true), [true, false, false, true]),
            ((true, false, false, false), [false, true, true, false]),
            ((true, false, false, true), [false, true, true, false]),
            ((true, false, true, false), [true, true, true, true]),
            ((true, false, true, true), [true, true, true, true]),
            ((false, true, false, false), [true, true, true, false]),
            ((false, true, false, true), [true, false, true, false]),
            ((false, true, true, false), [true, true, true, true]),
            ((false, true, true, true), [true, false, true, true]),
            ((false, false, false, false), [true, true, true, false]),
            ((false, false, false, true), [true, true, true, false]),
            ((false, false, true, false), [true, true, true, true]),
            ((false, false, true, true), [true, true, true, true]),
        ];
        for ((exists, valid, loading, grid), expected) in matrix {
            let project = matrix_project(exists, valid);
            let items = row_actions::menu_items(
                &env.locales,
                language,
                &project,
                grid,
                false,
                loading,
                &weak,
            );
            let disabled: Vec<bool> = items.iter().map(|item| item.is_disabled()).collect();
            assert_eq!(
                disabled, expected,
                "rules for ({exists}, {valid}, loading {loading}, grid {grid})"
            );
        }
    }

    /// The row menu's selections dispatch through the item's boxed
    /// `on_select`: open-directory no-ops on a path missing from disk (the
    /// old `utilOpen` guard), rename seeds the display name from the loaded
    /// list, remove derives `is_exists` from it, and copy opens the copy
    /// dialog in place.
    #[gpui::test]
    async fn row_menu_selections_drive_the_dialogs(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, dir, _runtime) = test_env();
        let window = cx.add_window(|_, _| {
            let mut view = ProjectsView::new(env.clone());
            view.seed_for_capture(seeded_projects(), capture_seed());
            view
        });
        cx.run_until_parked();
        let mut vtc = VisualTestContext::from_window(*window, cx);
        let entity = window.root(&mut vtc).unwrap();
        let weak = entity.downgrade();
        let language = vtc
            .read_window(&window, |view, cx| view.read(cx).language)
            .unwrap();
        let project_at = |path: &str| -> TauriProject {
            serde_json::from_value(serde_json::json!({
                "name": "MyWorld",
                "path": path,
                "project_type": "Worlds",
                "unity": "2022.3.62f1",
                "unity_revision": null,
                "last_modified": NOW_MS,
                "created_at": NOW_MS,
                "display_name": "My Cool World",
                "favorite": true,
                "is_exists": true,
                "is_valid": true
            }))
            .unwrap()
        };
        let items_for = |project: &TauriProject| {
            row_actions::menu_items(&env.locales, language, project, false, false, false, &weak)
        };
        let my_world = "/home/tester/Projects/MyWorld";

        // Open-directory on a path missing from disk: the guard logs and
        // returns — no dialog, no toast.
        let missing = dir.path().join("missing-world");
        let items = items_for(&project_at(&missing.to_string_lossy()));
        let on_select = items.into_iter().next().unwrap().on_select;
        vtc.update(move |window, app| on_select.unwrap()(window, app));
        let (dialog, toasts) = vtc
            .read_window(&window, |view, cx| {
                let view = view.read(cx);
                (view.dialog.is_none(), view.toasts.len())
            })
            .unwrap();
        assert!(
            dialog,
            "open-directory on a missing path must not open a dialog"
        );
        assert_eq!(toasts, 0, "open-directory on a missing path must not toast");

        // Rename seeds the old display name from the loaded list.
        let items = items_for(&project_at(my_world));
        let on_select = items.into_iter().nth(2).unwrap().on_select;
        vtc.update(move |window, app| on_select.unwrap()(window, app));
        let rename = vtc
            .read_window(&window, |view, cx| match &view.read(cx).dialog {
                Some(ProjectDialog::Rename(state)) => Some((
                    state.name.clone(),
                    state.initial.clone(),
                    state.project_path.clone(),
                    state.pending,
                )),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            rename,
            Some((
                "My Cool World".to_string(),
                "My Cool World".to_string(),
                my_world.to_string(),
                false
            ))
        );

        // Remove derives `is_exists` from the loaded list.
        let items = items_for(&project_at(my_world));
        let on_select = items.into_iter().nth(3).unwrap().on_select;
        vtc.update(move |window, app| on_select.unwrap()(window, app));
        let remove = vtc
            .read_window(&window, |view, cx| match &view.read(cx).dialog {
                Some(ProjectDialog::Remove(state)) => {
                    Some((state.project_path.clone(), state.is_exists, state.pending))
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            remove,
            Some((my_world.to_string(), true, false)),
            "the loaded list marks the project as existing"
        );

        // Copy opens the copy dialog in place — the list menu's entry keeps
        // `navigate_on_success` false. The name check settles on a timer;
        // the generation guard keeps it from touching later state.
        let items = items_for(&project_at(my_world));
        let on_select = items.into_iter().nth(1).unwrap().on_select;
        vtc.update(move |window, app| on_select.unwrap()(window, app));
        vtc.run_until_parked();
        let copy = vtc
            .read_window(&window, |view, cx| match &view.read(cx).dialog {
                Some(ProjectDialog::Copy(state)) => Some((
                    state.project_path.clone(),
                    state.name_raw.clone(),
                    state.navigate_on_success,
                )),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            copy,
            Some((my_world.to_string(), "MyWorld-Copy".to_string(), false))
        );
    }
}
