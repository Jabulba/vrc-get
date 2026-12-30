/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Anchored project, editor and package menus.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement, Pixels,
    Stateful, Window, div,
};

use alcom_core::dto::TauriPackage;

use crate::i18n::{Language, LocaleSet, Values};
use crate::manage::changes::RequestedOperation;
use crate::manage::rows::{PackageLatestInfo, PackageRowInfo};
use crate::manage::view::{ManageScreen, MigrationCard};
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::{on_manage_click, on_view_action, on_view_open_change};
use crate::widgets::context_menu::ContextMenu;
use crate::widgets::dropdown::MenuItem;

/// The row's install action: its latest version (the old `installLatest`).
pub fn row_install_operation(row: &PackageRowInfo) -> Option<RequestedOperation> {
    match &row.latest {
        PackageLatestInfo::Contains {
            pkg,
            has_unity_incompatible_latest,
        } => Some(RequestedOperation::Install {
            pkg: pkg.clone(),
            has_unity_incompatible_latest: *has_unity_incompatible_latest,
        }),
        PackageLatestInfo::Upgradable {
            pkg,
            has_unity_incompatible_latest,
        } => Some(RequestedOperation::Install {
            pkg: pkg.clone(),
            has_unity_incompatible_latest: *has_unity_incompatible_latest,
        }),
        PackageLatestInfo::None => None,
    }
}

/// The row's remove action (the old `remove`).
pub fn row_remove_operation(row: &PackageRowInfo) -> RequestedOperation {
    RequestedOperation::Remove {
        display_name: row.display_name.clone(),
        package_id: row.id.clone(),
    }
}

/// The row's reinstall action (the old `reinstallPackage`: a
/// single-package `bulkReinstalled`).
pub fn row_reinstall_operation(row: &PackageRowInfo) -> RequestedOperation {
    RequestedOperation::BulkReinstalled {
        package_ids: vec![row.id.clone()],
    }
}

/// A version-menu pick: install that version (the old row select's
/// `onValueChange`).
pub fn version_install_operation(pkg: &TauriPackage) -> RequestedOperation {
    RequestedOperation::Install {
        pkg: pkg.clone(),
        has_unity_incompatible_latest: false,
    }
}

/// The project menu's item keys (the old `DropdownMenuContentBody`'s
/// order): the launch options, the forget-unity-path entry — visible
/// only while the project has a saved Unity path (the old
/// `unityPath &&`) — and the fixed tail.
pub fn project_menu_keys(saved_unity_path: &Option<Option<String>>) -> Vec<&'static str> {
    let mut keys = vec!["projects:menuitem:change launch options"];
    if saved_unity_path
        .as_ref()
        .is_some_and(|saved| saved.is_some())
    {
        keys.push("projects:menuitem:forget unity path");
    }
    keys.extend_from_slice(&[
        "projects:menuitem:open directory",
        "projects:menuitem:copy project",
        "projects:set project display name",
        "projects:menuitem:backup",
        "projects:remove project",
    ]);
    keys
}

/// The manage menu-trigger probe — the anchor ceremony for the menus
/// that render in a separate overlay pass (the GLOSSARY's *probe-window*
/// anchor mode; finding F4).
///
/// [`MenuProbe::wrap`] wraps the trigger in a transparent div whose
/// `on_children_prepainted` listener records the trigger's window-space
/// bounds into the probe's cell on every prepaint. The trigger's click
/// handler — [`MenuProbe::click`], built in the same render pass —
/// captures the same cell, so a click copies the bounds this pass's
/// probe recorded into the menu's open state and the menu anchors below
/// the trigger ([`ContextMenu::open_below`]) instead of at the pointer.
///
/// The cell belongs to the render pass, not the screen state: every row
/// builds its own probe, so each row's probe writes only its own row's
/// bounds — row *k*'s menu anchors at row *k*'s trigger even though
/// every row's probe repaints into its own cell each pass.
///
/// gpui's prepaint bounds are window-space — `Window::layout_bounds`
/// bakes the accumulated element offset (the rows scroll container
/// included) into the origin — so the probe also works for the triggers
/// inside the rows scroll. The probe is a plain block div around a
/// single child, so it is layout-neutral: every trigger keeps its own
/// box. The debug selector exposes the probe's bounds to the tests'
/// `VisualTestContext::debug_bounds` (recording is debug-only; release
/// builds compile the no-op).
pub(crate) struct MenuProbe {
    cell: Rc<RefCell<Option<Bounds<Pixels>>>>,
    selector: String,
}

impl MenuProbe {
    pub(crate) fn new(selector: impl Into<String>) -> Self {
        Self {
            cell: Rc::new(RefCell::new(None)),
            selector: selector.into(),
        }
    }

    /// The trigger's click ceremony: runs `open` with the trigger's
    /// probed window-space bounds (this pass's probe recorded them into
    /// the shared cell). The `open` action writes the screen's menu open
    /// state and owns the notify (the cores never auto-notify).
    pub(crate) fn click(
        &self,
        weak: &gpui::WeakEntity<ProjectsView>,
        open: impl Fn(&mut ManageScreen, Option<Bounds<Pixels>>, &mut Context<ProjectsView>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let cell = Rc::clone(&self.cell);
        on_manage_click(weak, move |manage, cx| {
            let bounds = *cell.borrow();
            open(manage, bounds, cx);
        })
    }

    /// Wraps `trigger` in the per-pass bounds probe.
    pub(crate) fn wrap(self, trigger: impl IntoElement) -> Div {
        let Self { cell, selector } = self;
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(bounds) = children.first() {
                    *cell.borrow_mut() = Some(*bounds);
                }
            })
            .debug_selector(move || selector.clone())
            .child(trigger)
    }
}

/// One context-menu panel plus its dismiss handler: the shared tail of
/// every manage menu — open below the trigger's `trigger` bounds (the
/// old radix placement; `width_match` reproduces the old `Select`
/// content's trigger-width matching), and clear the screen's menu field
/// (`close`) when the menu closes.
#[allow(clippy::too_many_arguments)]
fn menu_panel(
    menus: &mut Vec<Stateful<Div>>,
    weak: &gpui::WeakEntity<ProjectsView>,
    name: &'static str,
    items: Vec<MenuItem>,
    handles: &[gpui::FocusHandle],
    trigger: Bounds<Pixels>,
    width_match: bool,
    theme: &Theme,
    close: fn(&mut ManageScreen),
) {
    let mut menu = ContextMenu::new(name, items, handles)
        .open_below(trigger, theme.spacing.menu_side_offset)
        .on_open_change(on_view_open_change(weak, move |open, view, cx| {
            if !open {
                if let Some(manage) = view.manage.as_mut() {
                    close(manage);
                }
                cx.notify();
            }
        }));
    if width_match {
        // The old radix `Select` content width-matches its trigger
        // (select.tsx: the viewport's `min-w-[var(--radix-select-trigger-width)]`).
        menu = menu.menu_width(trigger.size.width);
    }
    menus.push(menu.build(theme));
}

/// The anchored menus: the Unity version list, the project menu, the
/// upgrade-all split, the reinstall-all dropdown, the package filters, the
/// row menu and the row version selector.
pub fn menus(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Vec<Stateful<Div>> {
    let mut menus = Vec::new();
    let weak = cx.entity().downgrade();

    // The Unity version menu: the compatible versions, then the
    // separator and the unsupported group for a VRChat project.
    if let Some(trigger) = manage.unity_menu_below {
        manage.unity_handles.clear();
        let entries = manage.unity_version_list();
        let mut items: Vec<MenuItem> = Vec::with_capacity(entries.len() + 1);
        if let Some(data) = manage.load.data()
            && data.details.unity.0 == 2022
            && let Some(request) =
                super::migration::migration_requests_for(&data.details, &data.unity_versions)
                    .into_iter()
                    .find(|r| matches!(r.card, MigrationCard::Major { .. }))
        {
            manage.unity_handles.push(cx.focus_handle());
            items.push(
                MenuItem::new(format!("Migrate to Unity {}", request.target_version)).on_select(
                    on_view_action(&weak, move |view, cx| {
                        if let Some(m) = view.manage.as_mut() {
                            m.start_migration(
                                request.target_version.clone(),
                                request.may_use_china_variant,
                                language,
                                cx,
                            );
                        }
                    }),
                ),
            );
        }
        for (index, entry) in entries.iter().enumerate() {
            let selected = manage.unity_selected == Some(index);
            manage.unity_handles.push(cx.focus_handle());
            items.push(
                MenuItem::new(if selected {
                    format!("✓ {}", entry.name)
                } else {
                    entry.name.clone()
                })
                .on_select(on_view_action(&weak, {
                    let target = entry.name.clone();
                    move |view, cx| {
                        if let Some(manage) = view.manage.as_mut() {
                            // Like the old `UnityVersionSelector`, the dropdown never
                            // allows the China variant.
                            manage.start_migration(target.clone(), false, language, cx);
                        }
                    }
                })),
            );
            // The group boundary: the separator before the first
            // unsupported entry (the old `SelectSeparator`).
            if index > 0 && entry.unsupported && !entries[index - 1].unsupported {
                manage.unity_handles.push(cx.focus_handle());
                items.insert(items.len(), MenuItem::new("").disabled());
            }
        }
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-unity",
            items,
            &manage.unity_handles,
            trigger,
            // The old `UnityVersionSelector` is a radix `Select`: its
            // content width-matches the trigger.
            true,
            theme,
            |manage| manage.unity_menu_below = None,
        );
    }

    // The project menu (`ProjectButton`'s dropdown), fully wired (tickets
    // #029, #030): launch options fetch the saved arguments and open the
    // dialog; forget unity path (only while a path is saved — the old
    // `unityPath &&`) clears the override; open directory hands the path
    // to the OS file manager; copy opens the shared copy dialog
    // (navigating to the copy's manage screen on success — the old
    // `copyProject`'s manage entry); set display name opens the shared
    // rename dialog; backup opens the standalone backup dialog; remove
    // opens the confirmation with the manage entry's hardcoded `is_exists`.
    if let Some(trigger) = manage.project_menu_below {
        let project_path = manage.project_path.clone();
        let mut items = Vec::new();
        let keys = project_menu_keys(&manage.project_unity_path);
        manage
            .project_handles
            .resize_with(keys.len(), || cx.focus_handle());
        for key in keys {
            let base = crate::projects::row_actions::project_action(locales, language, key);
            let mut item = match key {
                "projects:menuitem:change launch options" => {
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        view.open_launch_options_dialog(path.clone(), cx);
                    }))
                }
                "projects:menuitem:forget unity path" => {
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        if let Some(manage) = view.manage.as_mut() {
                            manage.forget_unity_path(language, cx);
                        }
                    }))
                }
                "projects:menuitem:open directory" => {
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, _| {
                        view.menu_open_directory(path.clone());
                    }))
                }
                "projects:menuitem:copy project" => {
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        // The old `copyProject(projectPath,
                        // navigate)`: the manage entry navigates
                        // to the copy's manage screen on success.
                        view.open_copy_dialog(path.clone(), true, cx);
                    }))
                }
                "projects:set project display name" => {
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        view.open_rename_dialog(path.clone(), cx);
                    }))
                }
                "projects:menuitem:backup" => {
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        view.open_backup_dialog(path.clone(), cx);
                    }))
                }
                _ => {
                    // "projects:remove project" — destructive below.
                    let path = project_path.clone();
                    base.on_select(on_view_action(&weak, move |view, cx| {
                        // The old manage entry hardcodes
                        // `is_exists: true`.
                        view.open_remove_dialog(path.clone(), true, cx);
                    }))
                }
            };
            if key == "projects:remove project" {
                item = item.destructive();
            }
            items.push(item);
        }
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-project",
            items,
            &manage.project_handles,
            trigger,
            false,
            theme,
            |manage| manage.project_menu_below = None,
        );
    }

    // The row context menu (reinstall / changelog / documentation).
    if let Some((pkg_id, trigger)) = manage.row_menu.clone() {
        let row_data = manage.rows.iter().find(|row| row.id == pkg_id).cloned();
        manage.row_menu_handles.clear();
        let mut items = Vec::new();
        if let Some(row_data) = &row_data {
            let installed = row_data.installed.is_some();
            let id = row_data.id.clone();
            let expanded = manage.workspace.expanded.as_ref() == Some(&id);
            manage.row_menu_handles.push(cx.focus_handle());
            items.push(
                MenuItem::new(if expanded {
                    "Hide details"
                } else {
                    "Show details"
                })
                .on_select(on_view_action(&weak, move |view, cx| {
                    if let Some(m) = view.manage.as_mut() {
                        m.toggle_details(&id);
                        cx.notify();
                    }
                })),
            );
            let changelog = row_data.changelog_url.as_ref().map(|url| url.url.clone());
            let documentation = row_data
                .documentation_url
                .as_ref()
                .map(|url| url.url.clone());
            let row_id = row_data.id.clone();
            manage.row_menu_handles.push(cx.focus_handle());
            let mut reinstall_item = MenuItem::new(locales.t(
                language,
                "projects:manage:menuitem:reinstall",
                &Values::new(),
            ));
            if !installed || row_data.visible_sources.is_empty() {
                reinstall_item = reinstall_item.disabled();
            }
            items.push(
                reinstall_item.on_select(on_view_action(&weak, move |view, cx| {
                    if let Some(manage) = view.manage.as_mut()
                        && let Some(row) = manage.rows.iter().find(|row| row.id == row_id).cloned()
                    {
                        manage.request_operation(row_reinstall_operation(&row), cx);
                    }
                })),
            );
            manage.row_menu_handles.push(cx.focus_handle());
            let mut changelog_item = MenuItem::new(locales.t(
                language,
                "projects:manage:menuitem:see changelog",
                &Values::new(),
            ));
            if changelog.is_none() {
                changelog_item = changelog_item.disabled();
            }
            items.push(changelog_item.on_select(move |_, _| {
                if let Some(url) = changelog.as_deref()
                    && let Err(err) = alcom_core::os::open_that(url)
                {
                    log::error!("failed to open {url}: {err}");
                }
            }));
            manage.row_menu_handles.push(cx.focus_handle());
            let mut documentation_item = MenuItem::new(locales.t(
                language,
                "projects:manage:menuitem:see documentation",
                &Values::new(),
            ));
            if documentation.is_none() {
                documentation_item = documentation_item.disabled();
            }
            items.push(documentation_item.on_select(move |_, _| {
                if let Some(url) = documentation.as_deref()
                    && let Err(err) = alcom_core::os::open_that(url)
                {
                    log::error!("failed to open {url}: {err}");
                }
            }));
            if installed {
                let operation = row_remove_operation(row_data);
                manage.row_menu_handles.push(cx.focus_handle());
                items.push(MenuItem::new("Remove").on_select(on_view_action(
                    &weak,
                    move |view, cx| {
                        if let Some(m) = view.manage.as_mut().filter(|m| !m.is_loading()) {
                            m.request_operation(operation.clone(), cx);
                        }
                    },
                )));
            }
        }
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-row",
            items,
            &manage.row_menu_handles,
            trigger,
            false,
            theme,
            |manage| manage.row_menu = None,
        );
    }

    // The row version selector menu: the compatible versions, then the
    // separator + `Incompatibles` group.
    if let Some((pkg_id, trigger)) = manage.version_menu_below.clone() {
        let row_data = manage.rows.iter().find(|row| row.id == pkg_id).cloned();
        manage.version_handles.clear();
        let mut items = Vec::new();
        if let Some(row_data) = &row_data {
            // The old selector returns early when the picked version is the
            // installed one.
            let installed_version = row_data.installed.as_ref().map(|info| info.version.clone());
            for (name, pkg) in &row_data.unity_compatible {
                manage.version_handles.push(cx.focus_handle());
                let version = name.clone();
                let pkg = pkg.clone();
                let installed = installed_version.clone();
                items.push(MenuItem::new(version).on_select(on_view_action(
                    &weak,
                    move |view, cx| {
                        // The old selector returns early on the installed version.
                        if installed.as_ref() == Some(&pkg.base.version) {
                            return;
                        }
                        if let Some(manage) = view.manage.as_mut() {
                            manage.request_operation(version_install_operation(&pkg), cx);
                        }
                    },
                )));
            }
            if !row_data.unity_incompatible.is_empty() && !row_data.unity_compatible.is_empty() {
                manage.version_handles.push(cx.focus_handle());
                items.push(MenuItem::new("").disabled());
                manage.version_handles.push(cx.focus_handle());
                items.push(
                    MenuItem::new(locales.t(
                        language,
                        "projects:manage:incompatible packages",
                        &Values::new(),
                    ))
                    .disabled(),
                );
            }
            for (name, pkg) in &row_data.unity_incompatible {
                manage.version_handles.push(cx.focus_handle());
                let version = name.clone();
                let pkg = pkg.clone();
                let installed = installed_version.clone();
                items.push(MenuItem::new(version).on_select(on_view_action(
                    &weak,
                    move |view, cx| {
                        // The old selector returns early on the installed version.
                        if installed.as_ref() == Some(&pkg.base.version) {
                            return;
                        }
                        if let Some(manage) = view.manage.as_mut() {
                            manage.request_operation(version_install_operation(&pkg), cx);
                        }
                    },
                )));
            }
        }
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-version",
            items,
            &manage.version_handles,
            trigger,
            // The old row version selector is a radix `Select`: its
            // content width-matches the trigger.
            true,
            theme,
            |manage| manage.version_menu_below = None,
        );
    }

    menus
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppEnv;
    use gpui::{Styled, px};

    use crate::manage::view::ManageData;
    use crate::projects_view::CaptureSeed;
    use crate::test_support::test_env;
    use crate::theme::ThemeMode;
    use crate::widgets::test_support::{
        assert_pixel_near, capture_widget, parse_hex, pixel_rgb, point,
    };
    use alcom_core::dto::TauriVersion;
    use alcom_core::operations::projects::TauriProjects;

    use gpui::{
        AppContext, FocusHandle, Modifiers, Render, Size, TestAppContext, VisualTestContext,
        Window, rgb,
    };

    /// Project and package data for the package manager interaction tests.
    const MANAGE_FIXTURE: &str = include_str!("../../tests/fixtures/manage-states.json");

    /// The fixture's timestamp in milliseconds since the Unix epoch.
    const NOW_MS: i64 = 1_781_524_800_000;

    /// The seeded manage screen: the fixture's four queries, its projects
    /// list and the fixture's seed fields — the parity capture's setup.
    /// One deviation: the fixture's single upgradable row yields ONE
    /// upgrade-all action, and the split's chevron (the menu's trigger)
    /// renders only with two — a major-upgrade version is added so the
    /// stable and non-breaking latests differ.
    fn seeded_manage_view(env: AppEnv) -> ProjectsView {
        let fixture: serde_json::Value = serde_json::from_str(MANAGE_FIXTURE).unwrap();
        let commands = &fixture["commands"];
        let payload = |key: &str| commands[key].clone();
        let mut data = ManageData {
            details: serde_json::from_value(payload("project_details")).unwrap(),
            packages: serde_json::from_value(payload("environment_packages")).unwrap(),
            repositories: serde_json::from_value(payload("environment_repositories_info")).unwrap(),
            unity_versions: serde_json::from_value(payload("environment_unity_versions")).unwrap(),
        };
        let updatable = data
            .packages
            .iter()
            .find(|pkg| pkg.base.name == "com.example.updatable")
            .expect("the fixture carries an updatable package");
        let mut major = updatable.clone();
        major.base.version = TauriVersion {
            major: 2,
            minor: 0,
            patch: 0,
            pre: String::new(),
            build: String::new(),
        };
        data.packages.push(major);

        let projects: TauriProjects = serde_json::from_value(payload("environment_projects"))
            .expect("commands.environment_projects must be a TauriProjects payload");
        let project_path = projects
            .projects()
            .first()
            .expect("the fixture names a project")
            .path()
            .to_string();
        let seed = CaptureSeed {
            theme: ThemeMode::parse(commands["environment_theme"].as_str().unwrap_or("light")),
            sorting: commands["environment_get_project_sorting"]
                .as_str()
                .unwrap_or("lastModified")
                .to_string(),
            now_ms: NOW_MS,
            app_version: fixture["globalInfo"]["version"]
                .as_str()
                .expect("globalInfo.version")
                .to_string(),
        };
        let mut view = ProjectsView::new(env);
        view.seed_for_capture(projects, seed);
        view.seed_manage_for_capture(project_path, data, None);
        view
    }

    /// The center of a trigger's bounds — the click point.
    fn center(bounds: &Bounds<Pixels>) -> gpui::Point<Pixels> {
        gpui::point(
            gpui::px(f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0),
            gpui::px(f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.0),
        )
    }

    /// Closes every menu: each trigger is checked from a clean state —
    /// an open panel can occlude the next trigger.
    fn reset_menus(cx: &mut VisualTestContext, window: &gpui::WindowHandle<ProjectsView>) {
        cx.update_window(**window, |view, _, app| {
            view.downcast::<ProjectsView>()
                .unwrap()
                .update(app, |view, cx| {
                    let manage = view.manage.as_mut().expect("the manage screen is open");
                    manage.unity_menu_below = None;
                    manage.project_menu_below = None;
                    manage.row_menu = None;
                    manage.version_menu_below = None;
                    cx.notify();
                })
        })
        .unwrap();
        cx.run_until_parked();
    }

    /// Clicks the trigger's center and asserts the menu's open state
    /// carries the trigger's probed bounds — the trigger's window-space
    /// box (finding F4), not the pointer point — then resets the menus.
    macro_rules! assert_trigger_anchor {
        ($cx:expr, $window:expr, $selector:expr, $field:ident $(, $width:expr)?) => {{
            let bounds = $cx
                .debug_bounds($selector)
                .unwrap_or_else(|| panic!("the `{}` trigger must render", $selector));
            assert!(
                bounds.size.width > gpui::px(0.0) && bounds.size.height > gpui::px(0.0),
                "the `{}` trigger must have a real box, got {bounds:?}",
                $selector
            );
            $cx.simulate_click(center(&bounds), Modifiers::default());
            $cx.run_until_parked();
            let opened = $cx
                .read_window($window, |view, cx| {
                    view.read(cx).manage.as_ref().unwrap().$field
                })
                .unwrap();
            $(let bounds = Bounds { size: gpui::size(gpui::px($width), bounds.size.height), ..bounds };)?
            assert_eq!(
                opened,
                Some(bounds),
                "the `{}` menu must anchor below its trigger's bounds, not at the pointer",
                $selector
            );
            reset_menus($cx, $window);
        }};
    }

    /// Each menu opens directly below its trigger, using the native menu width.
    #[gpui::test]
    async fn manage_menus_route_trigger_bounds_not_pointer(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let window = cx.add_window(|_, _| seeded_manage_view(env.clone()));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        // The header's Unity-version selector (a radix `Select`).
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-unity-trigger",
            unity_menu_below,
            237.
        );
        // The open-unity chevron (a `DropdownMenu`).
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-project-chevron",
            project_menu_below
        );
    }

    /// The two row menus anchor row-locally: the FIRST row's triggers
    /// open their menus at the first row's bounds — every row builds
    /// its own per-pass probe cell, so the last painted row cannot
    /// overwrite an earlier row's anchor.
    #[gpui::test]
    async fn row_menus_anchor_at_their_own_row_not_the_last_painted(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let window = cx.add_window(|_, _| seeded_manage_view(env.clone()));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        let rows = cx
            .read_window(&window, |view, cx| {
                view.read(cx)
                    .manage
                    .as_ref()
                    .unwrap()
                    .rows
                    .iter()
                    .map(|row| row.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap();
        // The fold sorts installed rows first (a stable sort keeps the
        // repository order within the group): base, updatable, yanked —
        // then the non-installed local package.
        assert_eq!(
            rows.first().map(String::as_str),
            Some("com.vrchat.base"),
            "the fixture's row order drives the row-menu selectors"
        );
        assert!(rows.len() >= 2, "several rows must render, got {rows:?}");

        // The row's version selector (a radix `Select`).
        let version_selector = "manage-row-version-com.vrchat.base";
        let bounds = cx
            .debug_bounds(version_selector)
            .expect("the row's version trigger must render");
        cx.simulate_click(center(&bounds), Modifiers::default());
        cx.run_until_parked();
        let opened = cx
            .read_window(&window, |view, cx| {
                view.read(cx)
                    .manage
                    .as_ref()
                    .unwrap()
                    .version_menu_below
                    .clone()
            })
            .unwrap();
        let mut bounds = bounds;
        bounds.size.width = gpui::px(190.);
        assert_eq!(
            opened,
            Some(("com.vrchat.base".to_string(), bounds)),
            "the row version menu must anchor at the first row's trigger"
        );
        reset_menus(&mut cx, &window);

        // The row's ellipsis menu (a `DropdownMenu`).
        let menu_selector = "manage-row-menu-com.vrchat.base";
        let bounds = cx
            .debug_bounds(menu_selector)
            .expect("the row's ellipsis trigger must render");
        cx.simulate_click(center(&bounds), Modifiers::default());
        cx.run_until_parked();
        let opened = cx
            .read_window(&window, |view, cx| {
                view.read(cx).manage.as_ref().unwrap().row_menu.clone()
            })
            .unwrap();
        assert_eq!(
            opened,
            Some(("com.vrchat.base".to_string(), bounds)),
            "the row menu must anchor at the first row's trigger"
        );
    }

    /// The host view for the manage menus' pixel contract: a fixed
    /// trigger rect on the kit's page blue plus the menu the manage
    /// screen's `menu_panel` builds — `open_below` at the theme's
    /// `menu_side_offset` and, for the two radix-`Select` menus
    /// (`width_match`), `menu_width`-matched to the trigger.
    struct MenuHost {
        theme: &'static Theme,
        width_match: bool,
        handles: Vec<FocusHandle>,
    }

    impl MenuHost {
        fn new(theme: &'static Theme, width_match: bool, cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                width_match,
                handles: (0..2).map(|_| cx.focus_handle()).collect(),
            }
        }
    }

    impl Render for MenuHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            // The row version trigger's box: `w-200`, `h-9` — the
            // width-match mode uses its real width.
            let trigger = Bounds {
                origin: point(20.0, 40.0),
                size: Size {
                    width: px(if self.width_match { 200.0 } else { 120.0 }),
                    height: px(36.0),
                },
            };
            let items = vec![MenuItem::new("Copy"), MenuItem::new("Delete")];
            let handles = self.handles.clone();
            let mut menu = ContextMenu::new("manage-mode-menu", items, &handles)
                .open_below(trigger, self.theme.spacing.menu_side_offset);
            if self.width_match {
                menu = menu.menu_width(trigger.size.width);
            }
            div()
                .size_full()
                .bg(rgb(0x2094f3))
                .child(menu.build(self.theme))
        }
    }

    /// The five dropdown menus' anchoring mode: `open_below` paints the
    /// panel below the trigger at the theme's `menu_side_offset` — the
    /// old `DropdownMenuContent`'s `sideOffset={4}`.
    #[cfg(target_os = "linux")]
    #[test]
    fn dropdown_mode_paints_the_panel_below_the_trigger_at_the_offset() {
        let theme = Theme::light();
        let img = capture_widget(
            |_, app| app.new(|cx| MenuHost::new(theme, false, cx)),
            Size {
                width: px(400.0),
                height: px(260.0),
            },
        );
        // Trigger (20,40) 120×36 + the 4px side offset → the panel's
        // top-left lands at (20,80): border 1px, padding 4px — (23,100)
        // sits in the padding band left of the rows: the popover token.
        assert_pixel_near(
            &img,
            23,
            100,
            parse_hex("#ffffff"),
            2,
            "the panel paints below the trigger",
        );
        // The 4px gap band between the trigger's bottom (76) and the
        // panel's top (80) stays page: the offset is the theme's
        // `menu_side_offset`, not zero.
        assert_pixel_near(
            &img,
            23,
            78,
            parse_hex("#2094f3"),
            2,
            "the side offset's gap band stays page",
        );
    }

    /// The two radix-`Select` menus' anchoring mode: `open_below` plus
    /// `menu_width` — the panel width-matches the trigger (the old
    /// `min-w-[var(--radix-select-trigger-width)]`).
    #[cfg(target_os = "linux")]
    #[test]
    fn select_mode_width_matches_the_trigger() {
        let theme = Theme::light();
        let img = capture_widget(
            |_, app| app.new(|cx| MenuHost::new(theme, true, cx)),
            Size {
                width: px(400.0),
                height: px(260.0),
            },
        );
        // Trigger (20,40) 200×36 → the panel spans x 20..220: (23,100)
        // is in the left padding band and (217,100) in the right one —
        // both the popover token.
        assert_pixel_near(
            &img,
            23,
            100,
            parse_hex("#ffffff"),
            2,
            "the panel paints below the trigger",
        );
        assert_pixel_near(
            &img,
            217,
            100,
            parse_hex("#ffffff"),
            2,
            "the panel's right padding band reaches the trigger's width",
        );
        // Past the panel's right edge the page shows through: the panel
        // is the trigger's width — not wider, and not the 8rem minimum
        // either (the shadow tints the edge, so this asserts "not
        // popover" rather than an exact page color).
        assert_ne!(
            pixel_rgb(&img, 226, 100),
            parse_hex("#ffffff"),
            "the panel stops at the trigger's width"
        );
    }
}
