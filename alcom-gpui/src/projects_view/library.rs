// SPDX-License-Identifier: MPL-2.0

//! Native project workspace. Paths identify projects across sorting and filtering.

mod arguments;
mod chrome;
mod collection;
mod covers;
mod details;
mod display;
mod editors;
mod incoming;
mod legacy;
mod logs;
mod manager;
mod navigation;
mod preferences;
mod prompt;
mod repositories;
mod resources;
mod search;
mod style;
mod templates;
#[cfg(test)]
mod tests;
mod updates;
mod user_packages;
#[cfg(all(test, target_os = "linux"))]
mod visual;

use super::*;
use alcom_core::config::{LibraryAccent, LibraryView, ProjectLibrary};
pub(in crate::projects_view) use covers::scan_project_covers;
use gpui::{ScrollHandle, UniformListScrollHandle, WeakEntity};
pub(crate) use legacy::LegacyMigration;
use listing::{PackageAction, ProjectTypeKind, SortingKey};
use navigation::Control;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};
use style::{AccentLabel, Palette, Size};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Worlds,
    Avatars,
}

pub(super) enum Panel {
    Sort(Point<Pixels>),
    Display(FocusHandle),
    Drawer(FocusHandle),
}

#[derive(Default)]
pub(super) struct Library {
    pub(super) navigation: navigation::Navigation,
    editor_missing: bool,
    pub(super) editor_dialog: Option<editors::EditorDialog>,
    prefs: ProjectLibrary,
    discovered_covers: HashMap<String, covers::DiscoveredCover>,
    cover_revision: usize,
    now_ms: i64,
    #[cfg(test)]
    pub(super) fixed_now_ms: Option<i64>,
    modified_timer: Option<gpui::Task<()>>,
    sorted: OnceCell<Rc<[usize]>>,
    favorites: bool,
    filter: Filter,
    selected: Option<String>,
    pub(super) menu: Option<Panel>,
    menu_focus: Vec<FocusHandle>,
    prompt_focus: Option<FocusHandle>,
    pub(super) argument_scroll: ScrollHandle,
    list_focus: Option<FocusHandle>,
    return_folder: Option<String>,
    pub(super) templates: templates::Workspace,
    pub(super) preferences: preferences::Workspace,
    pub(super) query_selected: bool,
    scroll: UniformListScrollHandle,
    strip_scroll: ScrollHandle,
    split_horizontal: Cell<bool>,
    detail_scroll: ScrollHandle,
    details: details::Details,
    details_task: Option<gpui::Task<()>>,
}

impl Library {
    pub(super) fn new(prefs: ProjectLibrary) -> Self {
        Self {
            prefs,
            ..Self::default()
        }
    }

    /// A refresh, metadata update, favorite change or new sort invalidates
    /// indices. Search and filters only narrow the current order.
    pub(super) fn invalidate_order(&mut self) {
        self.sorted.take();
    }

    pub(in crate::projects_view) fn apply_discovered_covers(
        &mut self,
        discovered: HashMap<String, covers::DiscoveredCover>,
    ) {
        if self.discovered_covers == discovered {
            return;
        }
        if discovered.iter().any(|(project, next)| {
            self.discovered_covers
                .get(project)
                .is_some_and(|prev| prev.edited_in_place(next))
        }) {
            self.cover_revision += 1;
        }
        self.discovered_covers = discovered;
    }

    pub(super) fn reset_scroll(&self) {
        self.scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.strip_scroll.set_offset(Default::default());
    }

    fn matcher(&self, query: &str, lang: Language) -> impl Fn(&TauriProject) -> bool {
        // Compute the translated aliases once per search, including for large libraries.
        let world =
            "world".contains(query) || lang.ui("common.world").to_lowercase().contains(query);
        let avatar =
            "avatar".contains(query) || lang.ui("common.avatar").to_lowercase().contains(query);
        move |project| {
            let kind = listing::project_type_kind(&project.project_type());
            (!self.favorites || project.favorite())
                && match self.filter {
                    Filter::All => true,
                    Filter::Avatars => kind == ProjectTypeKind::Avatars,
                    Filter::Worlds => kind == ProjectTypeKind::Worlds,
                }
                && (query.is_empty()
                    || listing::matches_search(project, query)
                    || project.path().to_lowercase().contains(query)
                    || project.unity().to_lowercase().contains(query)
                    || match kind {
                        ProjectTypeKind::Worlds => world,
                        ProjectTypeKind::Avatars => avatar,
                        ProjectTypeKind::Sdk2 => "sdk2".contains(query),
                        ProjectTypeKind::Unknown => "unknown".contains(query),
                    })
        }
    }

    pub(super) fn select(&mut self, path: String) {
        self.selected = Some(path);
        self.detail_scroll.set_offset(Default::default());
    }
}

pub(super) use navigation::workspace_key;

impl ProjectsView {
    fn library_source(&self) -> &[TauriProject] {
        match &self.state {
            ProjectListState::Loaded(state) => state.projects(),
            _ => &[],
        }
    }

    fn library_order(&self) -> Rc<[usize]> {
        let source = self.library_source();
        let sorted = self
            .library
            .sorted
            .get_or_init(|| listing::project_order(source, self.sorting).into());
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() && !self.library.favorites && self.library.filter == Filter::All {
            return sorted.clone();
        }
        let accepts = self.library.matcher(&query, self.language);
        sorted
            .iter()
            .copied()
            .filter(|&i| accepts(&source[i]))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn library_projects(&self) -> Vec<&TauriProject> {
        let source = self.library_source();
        self.library_order().iter().map(|&i| &source[i]).collect()
    }

    fn selected_position(&self, order: &[usize]) -> Option<usize> {
        let path = self.library.selected.as_deref()?;
        let source = self.library_source();
        order.iter().position(|&i| source[i].path() == path)
    }

    fn current_project(&self, order: &[usize]) -> Option<&TauriProject> {
        let position = self.selected_position(order).unwrap_or(0);
        Some(&self.library_source()[*order.get(position)?])
    }

    pub(super) fn library_open(&self) -> bool {
        self.manage.is_none()
            && self.setup.is_none()
            && self.settings.is_none()
            && self.packages.is_none()
            && self.logs.is_none()
    }

    fn open_collection(&mut self, favorites: bool, cx: &mut Context<Self>) {
        self.library.menu = None;
        self.open_projects(cx);
        if self.library.favorites != favorites {
            self.library.favorites = favorites;
            self.library.reset_scroll();
        }
        cx.notify();
    }

    pub(super) fn native_templates_open(&self) -> bool {
        self.packages
            .as_ref()
            .is_some_and(|s| s.tab() == PackagesTab::Templates)
    }

    pub(super) fn native_resource_open(&self) -> bool {
        self.packages.is_some()
    }

    pub(super) fn native_users_open(&self) -> bool {
        self.packages
            .as_ref()
            .is_some_and(|s| s.tab() == PackagesTab::UserPackages)
    }

    pub(super) fn native_repositories_open(&self) -> bool {
        self.packages
            .as_ref()
            .is_some_and(|screen| screen.tab() == PackagesTab::Repositories)
    }

    fn open_resource(&mut self, tab: PackagesTab, cx: &mut Context<Self>) {
        self.library.query_selected = false;
        self.library.menu = None;
        if !self.native_templates_open() || tab != PackagesTab::Templates {
            self.library.templates = Default::default();
        }
        if self.packages.is_none() {
            self.close_transients();
            self.packages = Some(PackagesScreen::new(self.env.clone()));
        }
        let screen = self.packages.as_mut().unwrap();
        screen.select_tab(tab);
        if tab == PackagesTab::UserPackages
            && let Some(folder) = self.library.return_folder.take()
        {
            screen.local.expanded = Some(folder);
            screen.local.reveal = Some(gpui::ScrollAnchor::for_handle(screen.local.scroll.clone()));
        }
        cx.notify();
    }

    fn set_layout(&mut self, layout: LibraryView, cx: &mut Context<Self>) {
        if self.library.prefs.view != layout {
            self.edit_library_preferences(cx, move |prefs| prefs.view = layout);
            self.library.scroll = UniformListScrollHandle::new();
            self.library.strip_scroll = ScrollHandle::new();
        }
        cx.notify();
    }

    fn inspect(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.library.select(path);
        self.set_layout(LibraryView::Split, cx);
        if let Some(focus) = &self.library.list_focus {
            focus.focus(window, cx);
        }
        if let Some(index) = self.selected_position(&self.library_order()) {
            self.library
                .reveal_project(index, self.library_metrics(window).1);
        }
    }

    /// Apply the same edit here and to the latest preferences under the profile lock.
    fn edit_library_preferences(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl Fn(&mut ProjectLibrary) + Send + 'static,
    ) {
        edit(&mut self.library.prefs);
        self.write_preferences(cx, move |config| {
            edit(config.gpui.project_library.get_or_insert_default());
        });
    }

    fn apply_library_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        if let Some(screen) = self.settings_form_mut() {
            screen.set_theme(mode.as_str().into());
        } else {
            self.theme_state.set_mode(mode);
            self.write_preferences(cx, move |config| config.theme = mode.as_str().into());
        }
        cx.notify();
    }

    pub(super) fn project_cover(&self, project_path: &str) -> Option<PathBuf> {
        if let Some(manual) = self.library.prefs.covers.get(project_path) {
            return Some(PathBuf::from(manual));
        }
        self.library
            .discovered_covers
            .get(project_path)
            .map(|cover| cover.path.clone())
    }

    fn set_cover(&mut self, path: String, cover: Option<PathBuf>, cx: &mut Context<Self>) {
        // A user can pick the same path after editing the file in place.
        self.library.cover_revision += 1;
        self.edit_library_preferences(cx, move |prefs| {
            if let Some(cover) = &cover {
                prefs
                    .covers
                    .insert(path.clone(), cover.to_string_lossy().into_owned());
                prefs.hide_covers = false;
            } else {
                prefs.covers.shift_remove(&path);
            }
        });
        cx.notify();
    }

    fn pick_cover(&mut self, project: String, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let selection = prompt_and_parse(
                cx,
                PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                },
                keep_paths,
            )
            .await;
            let path = match selection {
                PickerOutcome::Cancelled => return,
                PickerOutcome::Selected(mut paths) => paths.pop(),
                PickerOutcome::InvalidSelection | PickerOutcome::Failed(_) => None,
            };
            let valid = if let Some(path) = path
                .as_ref()
                .filter(|p| p.is_absolute() && p.to_str().is_some())
            {
                // Decode off the UI thread before replacing a working image.
                use gpui::Asset;
                let resource = gpui::Resource::Path(Arc::from(path.as_path()));
                let load = cx.update(|app| {
                    app.background_executor()
                        .clone()
                        .spawn(gpui::ImageAssetLoader::load(resource, app))
                });
                load.await.is_ok()
            } else {
                false
            };
            if let Some(view) = view.upgrade() {
                cx.update(|app| {
                    view.update(app, |view, cx| {
                        if valid {
                            view.set_cover(project, path, cx);
                        } else {
                            view.push_toast(
                                ToastKind::Error,
                                view.tr("general:toast:invalid file"),
                                cx,
                            );
                        }
                    })
                });
            }
        })
        .detach();
    }

    pub(super) fn add_library_actions(
        &self,
        items: &mut Vec<MenuItem>,
        p: &TauriProject,
        weak: &WeakEntity<Self>,
    ) {
        let available = p.is_exists() && p.is_valid() && !self.loading();
        let path = p.path().to_owned();
        let action = |key| row_actions::project_action(&self.env.locales, self.language, key);
        let package_action = PackageAction::for_project(p);
        let manage = if package_action.migration() {
            MenuItem::new(self.tr("projects:button:migrate")).icon(Icon::ArrowUp)
        } else {
            MenuItem::new(self.language.ui("library.manage_packages")).icon(Icon::Package)
        };
        items.insert(
            0,
            if available && package_action.enabled() {
                manage.on_select(on_view_action(weak, move |view, cx| {
                    view.open_project_packages(&path, cx)
                }))
            } else {
                manage.disabled()
            },
        );
        let path = p.path().to_owned();
        let backup = action("projects:menuitem:backup");
        items.insert(
            2,
            if available {
                backup.on_select(on_view_action(weak, move |view, cx| {
                    view.open_backup_dialog(path.clone(), cx)
                }))
            } else {
                backup.disabled()
            },
        );
        let has_manual_cover = self.library.prefs.covers.contains_key(p.path());
        let has_cover = self.project_cover(p.path()).is_some();
        let mut actions = vec![];
        if available {
            let path = p.path().to_owned();
            actions.push(action("projects:menuitem:change launch options").on_select(
                on_view_action(weak, move |view, cx| {
                    view.open_launch_options_dialog(path.clone(), cx)
                }),
            ));
            let path = p.path().to_owned();
            actions.push(
                action("projects:menuitem:forget unity path")
                    .on_select(on_view_action(weak, move |view, cx| {
                        view.forget_library_editor(path.clone(), cx)
                    })),
            );
        }
        let path = p.path().to_owned();
        actions.push(
            MenuItem::new(if has_cover {
                self.language.ui("library.change_cover")
            } else {
                self.language.ui("library.choose_cover")
            })
            .icon(Icon::Palette)
            .separator_before()
            .on_select(on_view_action(weak, move |view, cx| {
                view.pick_cover(path.clone(), cx)
            })),
        );
        if has_manual_cover {
            let path = p.path().to_owned();
            actions.push(
                MenuItem::new(self.language.ui("library.remove_cover"))
                    .icon(Icon::CircleMinus)
                    .destructive()
                    .on_select(on_view_action(weak, move |view, cx| {
                        view.set_cover(path.clone(), None, cx)
                    })),
            );
        }
        let before_remove = items.len().saturating_sub(1);
        items.splice(before_remove..before_remove, actions);
    }

    fn forget_library_editor(&mut self, path: String, cx: &mut Context<Self>) {
        let io = self.env.io.clone();
        let task = self
            .env
            .tokio
            .spawn(async move { set_unity_path(&io, path, None).await });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| match result {
                Ok(Ok(true)) => this.push_toast(
                    ToastKind::Success,
                    this.tr("projects:toast:forgot unity path"),
                    cx,
                ),
                Ok(Ok(false)) => this.push_toast(
                    ToastKind::Error,
                    this.language.ui("library.the_project_could_not_be_found"),
                    cx,
                ),
                err => {
                    log::error!("Failed to clear the project's Unity path: {err:?}");
                    this.push_toast(
                        ToastKind::Error,
                        this.language
                            .ui("library.could_not_clear_saved_unity_editor"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(super) fn library_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let Some(Panel::Sort(point)) = self.library.menu else {
            return None;
        };
        let weak = cx.entity().downgrade();
        let mut items = Vec::new();
        for (key, label) in listing::SORT_OPTIONS {
            items.push(
                MenuItem::new(self.tr(label))
                    .checked(self.sorting.key() == key)
                    .on_select(on_view_action(&weak, move |this, cx| {
                        this.set_sorting_key(key, cx)
                    })),
            );
        }
        items.push(
            MenuItem::new(if descending(self.sorting) {
                self.language.ui("library.sort_ascending")
            } else {
                self.language.ui("library.sort_descending")
            })
            .on_select(on_view_action(&weak, Self::reverse_sort_order)),
        );
        focus_menu(&items, &mut self.library.menu_focus, window, cx);
        Some(
            ContextMenu::new("library-options", items, &self.library.menu_focus)
                .open_at(Some(point))
                .menu_width(px(205.))
                .on_open_change(on_view_open_change(&weak, |open, view, cx| {
                    if !open {
                        view.library.menu = None;
                        cx.notify();
                    }
                }))
                .build(self.theme_state.theme()),
        )
    }
}

fn descending(sorting: listing::Sorting) -> bool {
    matches!(
        sorting.key(),
        SortingKey::LastModified | SortingKey::CreatedAt
    ) != sorting.reversed()
}
